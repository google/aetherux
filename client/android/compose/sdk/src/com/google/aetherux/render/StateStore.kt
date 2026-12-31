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
import dalvik.annotation.optimization.CriticalNative
import dalvik.annotation.optimization.FastNative

/**
 * High-performance, JNI-direct wrapper for the native Rust StateStore. Implements [AutoCloseable]
 * for explicit, deterministic native lifetime management.
 *
 * The `Long` this class holds is a generation-tagged handle into a native side table, not a heap
 * address. A handle from a closed store resolves to nothing and the call is a no-op, instead of
 * dereferencing freed memory.
 */
@androidx.compose.runtime.Stable
class StateStore internal constructor(deferNativeInit: Boolean) : AutoCloseable {
  constructor() : this(deferNativeInit = false)

  /**
   * Read on every native call, so a plain field; see `AetherHostState.nativeHandle` for why a
   * background cold boot still publishes it safely.
   */
  private var nativeHandle: Long = 0L
  @Volatile private var nativeInitDeferred: Boolean = deferNativeInit
  @Volatile private var closed = false
  internal val isClosed: Boolean
    get() = closed

  private var _keyStates:
    java.util.concurrent.ConcurrentHashMap<
      String,
      androidx.compose.runtime.MutableState<String?>,
    >? =
    null
  private val keyStates:
    java.util.concurrent.ConcurrentHashMap<String, androidx.compose.runtime.MutableState<String?>>
    get() =
      _keyStates
        ?: synchronized(this) {
          _keyStates
            ?: java.util.concurrent
              .ConcurrentHashMap<String, androidx.compose.runtime.MutableState<String?>>()
              .also { _keyStates = it }
        }

  private var _kotlinListeners: java.util.concurrent.CopyOnWriteArrayList<StateChangeListener>? =
    null
  private val kotlinListeners: java.util.concurrent.CopyOnWriteArrayList<StateChangeListener>
    get() =
      _kotlinListeners
        ?: synchronized(this) {
          _kotlinListeners
            ?: java.util.concurrent.CopyOnWriteArrayList<StateChangeListener>().also {
              _kotlinListeners = it
            }
        }

  @Volatile private var nativeMultiplexerRegistered = false
  private var _nativeMultiplexer: StateChangeListener? = null

  private fun obtainNativeMultiplexer(): StateChangeListener =
    _nativeMultiplexer
      ?: object : StateChangeListener {
          override fun onStateChanged(key: String, value: String) {
            val keyState = _keyStates?.get(key)
            val listeners = _kotlinListeners
            if (keyState == null && (listeners == null || listeners.isEmpty())) return
            // A structured (list / object) write carries an opaque version token; resolve it once
            // so neither Compose state nor host listeners ever see the token.
            val resolved = resolveChangeValue(key, value)
            keyState?.value = resolved
            if (listeners != null) {
              for (l in listeners) {
                l.onStateChanged(key, resolved)
              }
            }
          }
        }
        .also { _nativeMultiplexer = it }

  init {
    if (!deferNativeInit) {
      ensureNativeInitialized()
    }
  }

  internal fun ensureNativeInitialized(): Long {
    val existing = nativeHandle
    if (existing != 0L) return existing
    synchronized(this) {
      if (closed) throw IllegalStateException("StateStore has been closed!")
      var handle = nativeHandle
      if (handle != 0L) return handle
      JniSafe.ensureNativeLoaded()
      handle = nativeCreate()
      if (handle == 0L) throw OutOfMemoryError("Failed to allocate native StateStore")
      nativeHandle = handle
      nativeInitDeferred = false
      return handle
    }
  }

  /** Retrieves the native handle. Package-private so other JNI classes can access it. */
  internal fun getRawHandle(): Long {
    val handle = nativeHandle
    return if (handle != 0L) handle else rawHandleSlow()
  }

  /**
   * [getRawHandle] when the plain read saw 0: re-reads under the lock, then creates a deferred
   * store's native side, or throws if this store was closed.
   */
  private fun rawHandleSlow(): Long =
    synchronized(this) {
      val handle = nativeHandle
      when {
        handle != 0L -> handle
        nativeInitDeferred && !closed -> ensureNativeInitialized()
        else -> throw IllegalStateException("StateStore has been closed!")
      }
    }

  /** Reads a state variable from the native store. */
  fun getState(key: String): String? {
    val handle = getRawHandle()
    try {
      return nativeGetState(handle, key)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * [getState], or null once the store is closed, for a host's background drain, which can still be
   * running when its screen closes the store on the UI thread.
   */
  internal fun getStateUnlessClosed(key: String): String? {
    val handle =
      try {
        getRawHandle()
      } catch (e: IllegalStateException) {
        if (closed) return null else throw e
      }
    try {
      return nativeGetState(handle, key)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Returns a fine-grained Compose [androidx.compose.runtime.State] that recomposes only when [key]
   * changes, avoiding whole-tree invalidation.
   */
  fun observeState(key: String): androidx.compose.runtime.State<String?> {
    ensureMultiplexerRegistered()
    return keyStates.getOrPut(key) { androidx.compose.runtime.mutableStateOf(getState(key)) }
  }

  /** Mutates a state variable in the native store. */
  fun setState(key: String, value: String) {
    val handle = getRawHandle()
    try {
      nativeSetState(handle, key, value)
      _keyStates?.get(key)?.value = value
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Appends [chunk] onto [key] in place inside the native store (amortized O(1) growth, skipping
   * JSON parsing). Empty chunks and read-only keys are no-ops.
   */
  fun appendStateString(key: String, chunk: String) {
    if (chunk.isEmpty()) return
    val handle = getRawHandle()
    try {
      nativeAppendStateString(handle, key, chunk)
      _keyStates?.get(key)?.let { it.value = getState(key) }
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Deletes [key] from the native store, notifying listeners and clearing any cached value. */
  fun removeState(key: String) {
    val handle = getRawHandle()
    try {
      nativeRemoveState(handle, key)
      _keyStates?.get(key)?.value = ""
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates [key] against the native Rust route-trust write gate and writes [value] under the
   * effective key if permitted, returning the effective key (or null if rejected).
   */
  internal fun writeGatedStateNative(
    key: String,
    value: String,
    source: StateWriteSource,
    trusted: Boolean,
  ): String? {
    val handle = getRawHandle()
    try {
      val effective =
        nativeWriteGatedState(handle, key, value, source.ordinal, trusted) ?: return null
      _keyStates?.get(effective)?.value = value
      return effective
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * [writeGatedStateNative] for a value whose type is known rather than read from its spelling:
   * with [asJson] the JSON text is stored as the value it encodes, without it [value] is stored as
   * a string even when it spells a number or JSON (`StateStore::write_gated_typed_state`).
   */
  internal fun writeGatedTypedStateNative(
    key: String,
    value: String,
    asJson: Boolean,
    source: StateWriteSource,
    trusted: Boolean,
  ): String? {
    val handle = getRawHandle()
    try {
      val effective =
        nativeWriteGatedTypedState(handle, key, value, asJson, source.ordinal, trusted)
          ?: return null
      _keyStates?.get(effective)?.value = nativeGetState(handle, effective) ?: value
      return effective
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Sets whether the current route is trusted. On an untrusted route every expression read of a
   * `storage.*` / `session.*` key resolves to its `sandbox.`-prefixed copy, matching the write
   * gate, so a sandboxed screen can neither read nor write the host's persistent state.
   */
  fun setRouteTrusted(trusted: Boolean) {
    val handle = getRawHandle()
    try {
      nativeSetRouteTrusted(handle, trusted)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Holds an event for the screen's script; see [HostEvents.emit], which also wakes it. */
  internal fun holdHostEvent(type: String, payloadJson: String): Boolean {
    val handle = getRawHandle()
    try {
      return nativeEmitHostEvent(handle, type, payloadJson)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Refuses host events for good: this store shows another origin's app. */
  internal fun refuseHostEvents() {
    val handle = getRawHandle()
    try {
      nativeRefuseHostEvents(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Binds this store's `storage.*` keys to [layoutCache] under [namespace] (e.g. `"default"` for
   * the host app, `"origin:<origin>"` for a per-origin session), or clears the binding when
   * [layoutCache] is null or [namespace] is empty.
   */
  fun bindPersistentStorage(layoutCache: LayoutCache?, namespace: String) {
    val handle = getRawHandle()
    val cacheHandle = layoutCache?.getRawHandle() ?: 0L
    try {
      nativeBindPersistentStorage(handle, cacheHandle, namespace)
    } finally {
      if (layoutCache != null) JniSafe.reachabilityFence(layoutCache)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Returns the active persistent `storage.*` namespace (`"default"` when signed out,
   * `"account:<id>"` when signed in).
   */
  fun activeStorageNamespace(): String {
    val handle = getRawHandle()
    try {
      return nativeActiveStorageNamespace(handle) ?: "default"
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Applies an `AuthSnapshot` JSON payload to `sys.auth.*` (`STATE_SEMANTICS.md` §22). When the
   * effective signed-in account changes, atomically clears account-scoped state (`session.*`,
   * `resource.*`, entity arena, route data cache) and re-keys `storage.*` to `account:<id>` (or
   * `"default"` when signed out). Returns true if the effective signed-in account changed.
   */
  fun applyAuthSnapshotJson(snapshotJson: String, layoutCache: LayoutCache? = null): Boolean {
    val handle = getRawHandle()
    val cacheHandle = layoutCache?.getRawHandle() ?: 0L
    try {
      val changed = nativeApplyAuthSnapshotJson(handle, snapshotJson, cacheHandle)
      // Observed Compose states stay the same objects (composables hold them): refresh their
      // values from the store instead of dropping them, so bound UI keeps updating.
      refreshObservedStates(if (changed) null else AUTH_STATE_KEYS)
      if (changed) {
        ResourceCacheManager.clear()
      }
      return changed
    } finally {
      if (layoutCache != null) JniSafe.reachabilityFence(layoutCache)
      JniSafe.reachabilityFence(this)
    }
  }

  /** Re-reads [keys] (every observed key when null) into their observed Compose states. */
  private fun refreshObservedStates(keys: Collection<String>?) {
    val states = _keyStates ?: return
    val targets = keys ?: states.keys.toList()
    for (key in targets) {
      val state = states[key] ?: continue
      val current = getState(key)
      if (state.value != current) state.value = current
    }
  }

  /**
   * Marks `sys.auth.status` as `"signed_out"` and `sys.auth.account` as `null` after a 401 refresh
   * failure (`STATE_SEMANTICS.md` §22 Rule 3).
   */
  fun markAuthSignedOut() {
    val handle = getRawHandle()
    try {
      nativeMarkAuthSignedOut(handle)
      refreshObservedStates(AUTH_STATE_KEYS)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Publishes push notification permission and registration status into read-only
   * `sys.notifications.*` keys (`STATE_SEMANTICS.md` §25).
   */
  fun publishNotificationsState(permission: String, registered: Boolean) {
    val handle = getRawHandle()
    try {
      nativePublishNotificationsState(handle, permission, registered)
      refreshObservedStates(NOTIFICATIONS_STATE_KEYS)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates a notification tap against [allowedRoutes] and this store's bounded deduplication
   * history (`STATE_SEMANTICS.md` §25 rule 3).
   */
  fun evaluateNotificationTap(
    payloadJson: String,
    allowedRoutes: List<String>,
    coldStart: Boolean,
  ): NotificationTapOutcome {
    val handle = getRawHandle()
    try {
      return notificationTapOutcome(
        nativeEvaluateNotificationTap(handle, payloadJson, allowedRoutes.toTypedArray(), coldStart)
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Whether a cache invalidation [pattern] (`InvalidateResourcesParams.tag_pattern`) covers
   * [resourceId]: an anchored glob, `*` the only wildcard, matched against the id and the tags the
   * resource declares. The core's rule, shared with iOS and mirrored by web.
   */
  fun invalidationMatchesResource(pattern: String, resourceId: String): Boolean {
    val handle = getRawHandle()
    try {
      return nativeInvalidationMatchesResource(handle, pattern, resourceId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Registered `Resource` IDs on the mounted screen covered by [pattern], in sorted order. Paired
   * with [ResourceCacheManager] IDs so invalidation refetches declared resources even when their
   * initial fetch failed or was never cached, matching web.
   */
  fun matchedRegisteredResourceIds(pattern: String): List<String> {
    val handle = getRawHandle()
    try {
      return nativeMatchedRegisteredResourceIds(handle, pattern)?.toList() ?: emptyList()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Effective request URL of a registered `Resource` (`fetch_url_expr` if set, otherwise
   * `fetch_url`), or null when unknown, disabled, or empty.
   */
  fun resolveRegisteredResourceUrl(resourceId: String): String? {
    val handle = getRawHandle()
    try {
      return nativeResolveRegisteredResourceUrl(handle, resourceId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Registered screen resource ids whose `enabled` condition holds on mount, and records their
   * initial resolved URL so reactive dependency tracking can compare against it.
   */
  fun registeredResourceIdsToFetchOnMount(): List<String> {
    val handle = getRawHandle()
    try {
      return nativeRegisteredResourceIdsToFetchOnMount(handle)?.toList() ?: emptyList()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Registered screen resource ids whose reactive dependencies (`dep_keys`) intersect [changedKeys]
   * and whose effective URL or enabled status changed. Empty once the store is closed: a host's
   * background drain can still be running when its screen closes the store.
   */
  fun resourcesToRefetchForChangedKeys(changedKeys: Collection<String>): List<String> {
    if (changedKeys.isEmpty()) return emptyList()
    val handle =
      try {
        getRawHandle()
      } catch (e: IllegalStateException) {
        if (closed) return emptyList() else throw e
      }
    try {
      return nativeResourcesToRefetchForChangedKeys(handle, changedKeys.toTypedArray())?.toList()
        ?: emptyList()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Updates the declarative `loading_key` (and `resource.<id>.status`) for a registered resource.
   */
  fun setResourceLoading(resourceId: String, isLoading: Boolean) {
    val handle = getRawHandle()
    try {
      nativeSetResourceLoading(handle, resourceId, isLoading)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Updates the declarative `error_key`, `loading_key`, and `resource.<id>.error`/`status`. */
  fun setResourceError(resourceId: String, errorMessage: String) {
    val handle = getRawHandle()
    try {
      nativeSetResourceError(handle, resourceId, errorMessage)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** `stale_time_ms` of a registered resource; 0 when unknown or unset (always revalidate). */
  fun resourceStaleTimeMs(resourceId: String): Long {
    val handle = getRawHandle()
    try {
      return nativeResourceStaleTimeMs(handle, resourceId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Paints an entity-set resource from the global entity arena when the arena already holds the set
   * (hydrated or edited on another screen), marking it loaded. Returns false, changing nothing,
   * when the resource is not an entity set or the arena does not hold it yet.
   */
  fun hydrateEntitySetFromArena(resourceId: String): Boolean {
    val handle = getRawHandle()
    try {
      return nativeHydrateEntitySetFromArena(handle, resourceId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Records a key created under the ephemeral sandbox namespace. */
  fun recordSandboxKey(key: String) {
    val handle = getRawHandle()
    try {
      nativeRecordSandboxKey(handle, key)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Retrieves all active sandboxed state keys. */
  fun getSandboxKeys(): Set<String> {
    val handle = getRawHandle()
    try {
      val arr = nativeGetSandboxKeys(handle) ?: return emptySet()
      return arr.toSet()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Purges all ephemeral sandbox state variables. */
  fun purgeSandboxState() {
    val handle = getRawHandle()
    try {
      val keys = nativeGetSandboxKeys(handle) ?: emptyArray()
      nativePurgeSandboxState(handle)
      val states = _keyStates
      if (states != null) {
        for (k in keys) {
          states[k]?.value = ""
        }
      }
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Removes every route-scoped key before a route's layout is installed ([applyResolvedRoute]), so
   * the route's state is exactly its layout's `initial_state` plus the state that arrives with it.
   * Keys from an earlier route or an earlier visit never survive. Client-owned keys and on-device
   * synced `sys.experiments.*` flags stay: `storage.*`, `session.*`, `sys.*`, `sandbox.*` and
   * `_aether*`.
   */
  fun resetRouteState() {
    val handle = getRawHandle()
    try {
      val keys = nativeResetRouteState(handle) ?: emptyArray()
      val states = _keyStates
      if (states != null) {
        for (k in keys) {
          states[k]?.value = ""
        }
      }
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Decodes a 2xx server-action response body (`LayoutResponse` protobuf or JSON state envelope)
   * and applies all resulting state writes to this store through the native route-trust gate.
   */
  fun applyServerActionResponse(
    contentType: String?,
    body: ByteArray,
    targetKey: String,
    targetBinding: String,
    isTrusted: Boolean,
  ): Boolean {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return nativeApplyServerActionResponse(
        handle,
        contentType,
        body,
        targetKey,
        targetBinding,
        isTrusted,
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Decodes and applies a gRPC / gRPC-Web server-action response body (length-prefixed frames).
   * [grpcStatus] / [grpcMessage] are the response headers when present, else the status is read
   * from the body's trailer frame. A non-OK status applies nothing.
   */
  fun applyGrpcActionResponse(
    contentType: String?,
    body: ByteArray,
    grpcStatus: String?,
    grpcMessage: String?,
    targetKey: String,
    targetBinding: String,
    isTrusted: Boolean,
  ): GrpcActionOutcome {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return grpcOutcome(
        nativeApplyGrpcActionResponse(
          handle,
          contentType,
          body,
          grpcStatus,
          grpcMessage,
          targetKey,
          targetBinding,
          isTrusted,
        )
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Applies one unframed `ActionResponse` message from a successful call, as a host [GrpcTransport]
   * returns it.
   */
  fun applyActionResponse(
    message: ByteArray,
    targetKey: String,
    targetBinding: String,
    isTrusted: Boolean,
  ): GrpcActionOutcome {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return grpcOutcome(
        nativeApplyActionResponse(handle, message, targetKey, targetBinding, isTrusted)
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Decodes a `/_aether/api/v1/subscribe` SSE JSON push payload and applies its state updates
   * (through the `ServerResponse` route-trust gate) and any `tree_patches_proto` (with optional
   * `route_styles_proto`) in a single batch.
   */
  fun applyPushMessageJson(body: String, isTrusted: Boolean): Boolean {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return nativeApplyPushMessageJson(handle, body, isTrusted)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Decodes and applies a batch of SSE JSON push payloads in FIFO order, coalescing consecutive
   * `replace` / `append_text` operations per key inside a single transaction.
   */
  fun applyPushMessagesJson(bodies: Array<String>, isTrusted: Boolean): Boolean {
    if (bodies.isEmpty()) return true
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return nativeApplyPushMessagesJson(handle, bodies, isTrusted)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Convenience wrapper around [applyServerActionResponse] for trusted JSON server-action payloads.
   * Returns `false` without mutating state when [body] is not a valid JSON server-action envelope.
   */
  fun applyJsonResponse(body: String): Boolean {
    if (nativeJsonStateUpdates(body, JsonStateEnvelope.SERVER_RESPONSE.nativeCode) == null) {
      return false
    }
    return applyServerActionResponse(
      contentType = "application/json",
      body = body.toByteArray(Charsets.UTF_8),
      targetKey = "",
      targetBinding = "",
      isTrusted = true,
    )
  }

  /**
   * Decodes a 2xx `FETCH_RESOURCE` response body (`LayoutResponse`, `StateDelta`, or JSON) and
   * applies all resulting state writes to this store through the native route-trust gate, honoring
   * any `ResourceSpec` (`append_key` / `cursor_key`) registered for [resourceId]. Returns whether
   * the raw ([contentType], [body]) may be cached and replayed later through this same method
   * (false for paginated resources, or protobuf with no [resourceId] value), or null if the payload
   * could not be decoded.
   */
  fun applyResourceResponse(
    resourceId: String,
    contentType: String?,
    body: ByteArray,
    isTrusted: Boolean,
  ): Boolean? {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return when (nativeApplyResourceResponse(handle, resourceId, contentType, body, isTrusted)) {
        1 -> true
        0 -> false
        else -> null
      }
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Applies an RFC 6902-compliant Protobuf StateDelta [deltaBytes] to the native store. */
  fun applyStateDelta(deltaBytes: ByteArray) {
    val handle = getRawHandle()
    try {
      nativeApplyStateDelta(handle, deltaBytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates and applies a serialized `PatchEntitiesParams` batch (`COMMAND_TYPE_PATCH_ENTITIES`),
   * refreshing all affected `EntitySet`s and `EntityBinding` projections in a single batch.
   */
  fun applyEntityPatches(paramsBytes: ByteArray, isTrusted: Boolean): Int {
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return nativeApplyEntityPatches(handle, paramsBytes, isTrusted)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Rolls back an optimistic entity mutation frame by [rollbackId] and refreshes entity bindings.
   */
  fun rollbackEntityMutation(rollbackId: String): Boolean {
    if (rollbackId.isEmpty()) return false
    val handle = getRawHandle()
    try {
      ensureMultiplexerRegistered()
      return nativeRollbackEntityMutation(handle, rollbackId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Commits (discards) an optimistic entity mutation rollback frame by [rollbackId]. */
  fun commitEntityMutation(rollbackId: String): Boolean {
    if (rollbackId.isEmpty()) return false
    val handle = getRawHandle()
    try {
      return nativeCommitEntityMutation(handle, rollbackId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Moves the pending optimistic entity frame [from] to [to] and keeps it until it is committed or
   * rolled back: the offline action queue gives each queued action a frame of its own
   * (`STATE_SEMANTICS.md` §6a). `false` when [from] has no frame or [to] already names one.
   */
  fun renameEntityMutation(from: String, to: String): Boolean {
    if (from.isEmpty() || to.isEmpty()) return false
    val handle = getRawHandle()
    try {
      return nativeRenameEntityMutation(handle, from, to)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Which JSON envelope [jsonStateUpdates] is reading. Mirrors `JsonStateEnvelope` in the Rust
   * core, whose numbering the JNI call carries.
   */
  enum class JsonStateEnvelope(internal val nativeCode: Int) {
    /**
     * A server-action response body: `state_delta` / `stateDelta` when present, otherwise the whole
     * object is the state map.
     */
    SERVER_RESPONSE(0),
    /**
     * A `/_aether/api/v1/subscribe` event payload: only `state_delta` / `patch` / `operations`
     * arrays and a `dynamic_state` object carry state; the envelope itself never does.
     */
    PUSH_MESSAGE(1),
    /**
     * A bare JSON object merged key by key with no envelope at all, such as an `optimistic_state`
     * expression that evaluated to a map.
     */
    FLAT_OBJECT(2),
  }

  /**
   * Pops and returns all accumulated state changes since the last poll, each with the key's current
   * text (a structured list / object value as JSON text).
   */
  fun pollStateChanges(): List<StateChange> = drainStateChanges(resolveValues = true)

  /**
   * Pops all accumulated state changes since the last poll and returns only the changed keys, in
   * order. This is what the renderer feeds to [AetherHostState.applyChangedKeysFromBackground]: the
   * native tree reads the new values from the store itself, so a structured value is never
   * serialized to cross into Kotlin.
   */
  internal fun pollChangedKeys(): List<String> =
    drainStateChanges(resolveValues = false).map { it.key }

  private fun drainStateChanges(resolveValues: Boolean): List<StateChange> {
    // A host's background drain polls while its screen can close the store on the UI thread, so
    // checking `closed` first is not enough: the close can land between the check and the read.
    val handle =
      try {
        getRawHandle()
      } catch (e: IllegalStateException) {
        if (closed) return emptyList() else throw e
      }
    try {
      if (!nativeHasPendingStateChanges(handle)) return emptyList()

      val bytes = nativePollStateChanges(handle) ?: return emptyList()
      if (bytes.isEmpty()) return emptyList()

      val delta = ClientStateDelta.parseFrom(bytes)
      if (delta.operationsCount == 0) return emptyList()
      val list = ArrayList<StateChange>(delta.operationsCount)
      for (op in delta.operationsList) {
        val key =
          if (op.hasStatePath()) {
            op.statePath
          } else if (op.hasEntityId()) {
            op.entityId
          } else if (op.hasSetId()) {
            op.setId
          } else if (op.hasSessionPath()) {
            op.sessionPath
          } else if (op.hasStoragePath()) {
            op.storagePath
          } else {
            op.path
          }
        val value = if (op.hasValue()) LiteralValues.literalValueToStateString(op.value) else ""
        // A structured key's change carries the core's version marker, not its text; it is
        // resolved (serialized) only for a subscribed key or a caller that asked for values.
        _keyStates?.get(key)?.let { state -> state.value = resolveChangeValue(key, value) }
        list.add(StateChange(key, if (resolveValues) resolveChangeValue(key, value) else value))
      }
      return list
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** [value] itself, or the resolved text of [key] when [value] is a structured-value token. */
  private fun resolveChangeValue(key: String, value: String): String =
    if (value.startsWith(EVAL_VERSION_TOKEN_PREFIX)) getState(key) ?: "" else value

  private fun ensureMultiplexerRegistered() {
    if (nativeMultiplexerRegistered) return
    val shouldRegister =
      synchronized(this) {
        if (nativeMultiplexerRegistered) {
          false
        } else {
          nativeMultiplexerRegistered = true
          true
        }
      }
    if (shouldRegister) {
      val handle = getRawHandle()
      try {
        nativeRegisterListener(handle, obtainNativeMultiplexer())
      } finally {
        JniSafe.reachabilityFence(this)
      }
    }
  }

  /**
   * Closes the store. Idempotent.
   *
   * The store is unusable as soon as this returns: it is marked closed and its handle zeroed, so
   * every later call throws or is a no-op. The native side is freed afterwards on [NativeReaper]'s
   * thread, because a screen teardown calls this on the UI thread, and the native free waits on the
   * store's locks and releases its listeners' global references. Nothing can reach the handle once
   * it is queued; a stale copy elsewhere is generation-tagged and resolves to nothing. A viewport
   * bound to this store holds its own reference to the native store, so the order in which the two
   * are closed does not matter.
   */
  override fun close() {
    val handle: Long
    val unregisterListeners: Boolean
    synchronized(this) {
      closed = true
      nativeInitDeferred = false
      _kotlinListeners?.clear()
      _keyStates?.clear()
      handle = nativeHandle
      unregisterListeners = nativeMultiplexerRegistered
      nativeMultiplexerRegistered = false
      nativeHandle = 0L
    }
    SseSubscriptionRegistry.closeAll(this)
    ActiveFetchRegistry.cancelAll(this)
    RouterLocationRegistry.clear(this)
    HostEvents.clear(this)
    AetherBlobRegistry.releaseAll(this)
    if (handle != 0L) {
      NativeReaper.release {
        if (unregisterListeners) nativeUnregisterListeners(handle)
        nativeDestroy(handle)
      }
    }
  }

  /** Registers a listener to receive immediate callbacks when a state mutation occurs. */
  fun registerListener(listener: StateChangeListener) {
    ensureMultiplexerRegistered()
    kotlinListeners.addIfAbsent(listener)
  }

  /**
   * Removes a single previously registered [StateChangeListener] without affecting other listeners.
   */
  fun removeListener(listener: StateChangeListener) {
    _kotlinListeners?.remove(listener)
  }

  /** Unregisters all active state change listeners. */
  fun unregisterListeners() {
    _kotlinListeners?.clear()
    synchronized(this) { nativeMultiplexerRegistered = false }
    val handle = getRawHandle()
    try {
      nativeUnregisterListeners(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Begins transactional batching of state mutations. */
  fun beginBatch() {
    val handle = getRawHandle()
    try {
      nativeBeginBatch(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Commits transactional batching of state mutations and emits accumulated changes. */
  fun commitBatch() {
    val handle = getRawHandle()
    try {
      nativeCommitBatch(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Registers the host CLDR [AetherLocaleFormatter] (or clears it when `null` is passed) so
   * `formatNumber` and `formatDateTime` expressions delegate to ICU.
   */
  fun setLocaleFormatter(formatter: AetherLocaleFormatter?) {
    val handle = getRawHandle()
    try {
      nativeSetLocaleFormatter(handle, formatter)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Increments the native locale generation counter when the OS locale changes and refreshes
   * `sys.deviceLocale` from the registered [AetherLocaleFormatter].
   */
  fun bumpLocaleGeneration(): Long {
    val handle = getRawHandle()
    try {
      return nativeBumpLocaleGeneration(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Whether [url] is permitted by this MCP App guest store's `connectDomains` policy. */
  internal fun mcpAppIsConnectAllowed(url: String): Boolean {
    val handle = nativeHandle
    if (handle == 0L) return false
    try {
      return nativeMcpAppIsConnectAllowed(handle, url)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Drains queued `Aether.mcpApp.*` JSON-RPC requests/notifications from a guest store. */
  internal fun mcpAppDrainGuestRequests(): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeMcpAppDrainGuestRequests(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  interface StateChangeListener {
    fun onStateChanged(key: String, value: String)
  }

  companion object {
    private const val EVAL_VERSION_TOKEN_PREFIX = "\u0000__aether_eval_v"

    init {
      JniSafe.ensureNativeLoaded()
    }

    /**
     * The flat state writes a JSON [body] names in the given [envelope], in document order, without
     * applying any of them. Parsed by the Rust core (the SDK carries no JSON library), which
     * returns them as a `StateDelta`; the iOS SDK reads the same Rust function through uniffi, so
     * the two clients cannot disagree on the mapping. Callers push the result through
     * [applyGatedStateChanges].
     *
     * Returns null when [body] is not JSON of the shape the envelope accepts, so a malformed
     * payload is distinguishable from one that carries no state.
     */
    fun jsonStateUpdates(body: String, envelope: JsonStateEnvelope): List<StateChange>? {
      val bytes = nativeJsonStateUpdates(body, envelope.nativeCode) ?: return null
      if (bytes.isEmpty()) return emptyList()
      return stateChangesOf(ClientStateDelta.parseFrom(bytes))
    }

    /** Evaluates [rawKey] against the native Rust route-trust write gate. */
    fun gatedStateKey(rawKey: String, isTrusted: Boolean, source: Int): String? =
      nativeGatedStateKey(rawKey, isTrusted, source)

    /** Resolves the state-store key a form control or input reads from. */
    fun controlReadKey(rawKey: String, isTrusted: Boolean): String =
      nativeControlReadKey(rawKey, isTrusted)

    // Plain native: allocates the store and claims a table slot.
    @JvmStatic @Keep private external fun nativeCreate(): Long

    // Plain native: dropping the store releases its listeners' GlobalRefs,
    // and DeleteGlobalRef is a JNI call -- which a @CriticalNative, having
    // no JNIEnv and never leaving native state, may not make.
    @JvmStatic @Keep private external fun nativeDestroy(handle: Long)

    // Plain native: a `storage.*` read that misses in memory lazy-loads from
    // `LayoutCache`, which may upcall into `StorageProvider` on the JVM.
    @JvmStatic @Keep private external fun nativeGetState(handle: Long, key: String): String?

    // Plain native: notifies every registered listener, and on Android a
    // listener is a CallVoidMethod back into Kotlin.
    @JvmStatic @Keep private external fun nativeSetState(handle: Long, key: String, value: String)

    @JvmStatic
    @Keep
    private external fun nativeAppendStateString(handle: Long, key: String, chunk: String)

    @JvmStatic @Keep private external fun nativeRemoveState(handle: Long, key: String)

    // Plain native: parses a StateDelta and notifies listeners. Previously
    // declared here but registered nowhere, so it threw
    // UnsatisfiedLinkError on every call.
    @JvmStatic @Keep private external fun nativeApplyStateDelta(handle: Long, deltaBytes: ByteArray)

    // Plain native: parses JSON with serde_json into a serialized StateDelta
    // and allocates the byte[] for it. Touches no store, so it takes no
    // handle. Null when the body is not JSON the envelope accepts.
    @JvmStatic
    @Keep
    private external fun nativeJsonStateUpdates(body: String, envelope: Int): ByteArray?

    // @CriticalNative: two atomic loads on the lock-free change queue. No
    // JNIEnv, no allocation, no lock, and primitives only in and out, which
    // is what makes the critical tier legal here. It lets the polling loop
    // discover that nothing changed without the byte[] round trip below.
    @JvmStatic
    @Keep
    @CriticalNative
    private external fun nativeHasPendingStateChanges(handle: Long): Boolean

    // Plain native: drains the whole pending queue, builds a StateDelta
    // from it, serializes that and allocates a byte[] for the result, so
    // the work is bounded only by how far the queue has been allowed to
    // run ahead. Nullable: the native answers an empty queue with null
    // rather than allocating a zero-length array for the caller to inspect
    // and discard.
    @JvmStatic @Keep private external fun nativePollStateChanges(handle: Long): ByteArray?

    // Plain native: creates a GlobalRef and looks up a jmethodID.
    @JvmStatic
    @Keep
    private external fun nativeRegisterListener(handle: Long, listener: StateChangeListener)

    // Plain native: releases the listeners' GlobalRefs.
    @JvmStatic @Keep private external fun nativeUnregisterListeners(handle: Long)

    // @CriticalNative: a single atomic store behind a lock-free handle
    // lookup. No JNI, no allocation, no blocking.
    @JvmStatic @Keep @CriticalNative private external fun nativeBeginBatch(handle: Long)

    // Plain native: the commit is what fires the listeners, so it reaches
    // Java. This was @CriticalNative, which made those callbacks undefined
    // behavior.
    @JvmStatic @Keep private external fun nativeCommitBatch(handle: Long)

    @JvmStatic
    @Keep
    private external fun nativeWriteGatedState(
      handle: Long,
      key: String,
      value: String,
      source: Int,
      isTrusted: Boolean,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeWriteGatedTypedState(
      handle: Long,
      key: String,
      value: String,
      asJson: Boolean,
      source: Int,
      isTrusted: Boolean,
    ): String?

    @JvmStatic @Keep private external fun nativeRecordSandboxKey(handle: Long, key: String)

    // Plain native: one atomic store on the handle's store.
    @JvmStatic @Keep private external fun nativeSetRouteTrusted(handle: Long, trusted: Boolean)

    @JvmStatic
    @Keep
    private external fun nativeEmitHostEvent(
      handle: Long,
      type: String,
      payloadJson: String,
    ): Boolean

    @JvmStatic @Keep private external fun nativeRefuseHostEvents(handle: Long)

    @JvmStatic
    @Keep
    private external fun nativeBindPersistentStorage(
      handle: Long,
      cacheHandle: Long,
      namespace: String,
    )

    private val AUTH_STATE_KEYS =
      listOf("sys.auth", "sys.auth.status", "sys.auth.account", "sys.auth.accounts")

    @JvmStatic @Keep private external fun nativeActiveStorageNamespace(handle: Long): String?

    @JvmStatic
    @Keep
    private external fun nativeApplyAuthSnapshotJson(
      handle: Long,
      snapshotJson: String,
      cacheHandle: Long,
    ): Boolean

    @JvmStatic @Keep private external fun nativeMarkAuthSignedOut(handle: Long)

    private val NOTIFICATIONS_STATE_KEYS =
      listOf("sys.notifications", "sys.notifications.permission", "sys.notifications.registered")

    @JvmStatic
    @Keep
    private external fun nativePublishNotificationsState(
      handle: Long,
      permission: String,
      registered: Boolean,
    )

    @JvmStatic
    @Keep
    private external fun nativeEvaluateNotificationTap(
      handle: Long,
      payloadJson: String,
      allowedRoutes: Array<String>,
      coldStart: Boolean,
    ): Array<String?>?

    @JvmStatic
    @Keep
    private external fun nativeParseNotificationPayload(
      payloadJson: String,
      allowedRoutes: Array<String>,
    ): Array<String?>?

    /**
     * Stateless parse and route validation of a push notification JSON payload against
     * [allowedRoutes] without mutating tap-deduplication state (`STATE_SEMANTICS.md` §25 rule 4).
     */
    @JvmStatic
    fun parseNotificationPayload(
      payloadJson: String,
      allowedRoutes: List<String>,
    ): NotificationTapOutcome =
      notificationTapOutcome(
        nativeParseNotificationPayload(payloadJson, allowedRoutes.toTypedArray())
      )

    private fun notificationTapOutcome(raw: Array<String?>?): NotificationTapOutcome =
      if (raw == null || raw.size < 8) {
        NotificationTapOutcome.INVALID
      } else {
        NotificationTapOutcome(
          decision = raw[0] ?: "ignored_route",
          id = raw[1].orEmpty(),
          route = raw[2].orEmpty(),
          fullRoute = raw[3].orEmpty(),
          paramsJson = raw[4] ?: "{}",
          channel = raw[5].orEmpty(),
          title = raw[6].orEmpty(),
          body = raw[7].orEmpty(),
        )
      }

    // Plain native: a glob match under the store's resource-spec lock.
    @JvmStatic
    @Keep
    private external fun nativeInvalidationMatchesResource(
      handle: Long,
      pattern: String,
      resourceId: String,
    ): Boolean

    @JvmStatic
    @Keep
    private external fun nativeMatchedRegisteredResourceIds(
      handle: Long,
      pattern: String,
    ): Array<String>?

    @JvmStatic
    @Keep
    private external fun nativeResolveRegisteredResourceUrl(
      handle: Long,
      resourceId: String,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeRegisteredResourceIdsToFetchOnMount(handle: Long): Array<String>?

    @JvmStatic
    @Keep
    private external fun nativeResourcesToRefetchForChangedKeys(
      handle: Long,
      changedKeys: Array<String>,
    ): Array<String>?

    @JvmStatic
    @Keep
    private external fun nativeSetResourceLoading(
      handle: Long,
      resourceId: String,
      isLoading: Boolean,
    )

    @JvmStatic
    @Keep
    private external fun nativeSetResourceError(
      handle: Long,
      resourceId: String,
      errorMessage: String,
    )

    @JvmStatic
    @Keep
    private external fun nativeResourceStaleTimeMs(handle: Long, resourceId: String): Long

    @JvmStatic
    @Keep
    private external fun nativeHydrateEntitySetFromArena(handle: Long, resourceId: String): Boolean

    @JvmStatic @Keep private external fun nativeGetSandboxKeys(handle: Long): Array<String>?

    @JvmStatic @Keep private external fun nativePurgeSandboxState(handle: Long)

    @JvmStatic @Keep private external fun nativeResetRouteState(handle: Long): Array<String>?

    @JvmStatic
    @Keep
    private external fun nativeApplyServerActionResponse(
      handle: Long,
      contentType: String?,
      body: ByteArray,
      targetKey: String,
      targetBinding: String,
      isTrusted: Boolean,
    ): Boolean

    @JvmStatic
    @Keep
    private external fun nativeApplyPushMessageJson(
      handle: Long,
      body: String,
      isTrusted: Boolean,
    ): Boolean

    @JvmStatic
    @Keep
    private external fun nativeApplyPushMessagesJson(
      handle: Long,
      bodies: Array<String>,
      isTrusted: Boolean,
    ): Boolean

    @JvmStatic
    @Keep
    private external fun nativeApplyGrpcActionResponse(
      handle: Long,
      contentType: String?,
      body: ByteArray,
      grpcStatus: String?,
      grpcMessage: String?,
      targetKey: String,
      targetBinding: String,
      isTrusted: Boolean,
    ): Array<String?>?

    @JvmStatic
    @Keep
    private external fun nativeApplyActionResponse(
      handle: Long,
      message: ByteArray,
      targetKey: String,
      targetBinding: String,
      isTrusted: Boolean,
    ): Array<String?>?

    private fun grpcOutcome(raw: Array<String?>?): GrpcActionOutcome =
      if (raw == null || raw.size < 4) {
        GrpcActionOutcome(GRPC_STATUS_INTERNAL, "state store is closed", "", null)
      } else {
        GrpcActionOutcome(
          grpcStatus = raw[0]?.toIntOrNull() ?: GRPC_STATUS_INTERNAL,
          grpcMessage = raw[1].orEmpty(),
          resultText = raw[2].orEmpty(),
          effectiveTargetBinding = raw[3],
        )
      }

    private const val GRPC_STATUS_INTERNAL = 13

    @JvmStatic
    @Keep
    private external fun nativeApplyResourceResponse(
      handle: Long,
      resourceId: String,
      contentType: String?,
      body: ByteArray,
      isTrusted: Boolean,
    ): Int

    @JvmStatic
    @Keep
    @FastNative
    private external fun nativeGatedStateKey(
      rawKey: String,
      isTrusted: Boolean,
      source: Int,
    ): String?

    @JvmStatic
    @Keep
    @FastNative
    private external fun nativeControlReadKey(rawKey: String, isTrusted: Boolean): String

    @JvmStatic @Keep private external fun nativeSetLocaleFormatter(handle: Long, formatter: Any?)

    @JvmStatic @Keep private external fun nativeBumpLocaleGeneration(handle: Long): Long

    @JvmStatic
    @Keep
    private external fun nativeApplyEntityPatches(
      handle: Long,
      paramsBytes: ByteArray,
      isTrusted: Boolean,
    ): Int

    @JvmStatic
    @Keep
    private external fun nativeRollbackEntityMutation(handle: Long, rollbackId: String): Boolean

    @JvmStatic
    @Keep
    private external fun nativeCommitEntityMutation(handle: Long, rollbackId: String): Boolean

    @JvmStatic
    @Keep
    private external fun nativeRenameEntityMutation(handle: Long, from: String, to: String): Boolean

    @JvmStatic
    @Keep
    private external fun nativeMcpAppIsConnectAllowed(handle: Long, url: String): Boolean

    @JvmStatic @Keep private external fun nativeMcpAppDrainGuestRequests(handle: Long): ByteArray?

    private val DEFAULT_ICU_LOCALE_FORMATTER: IcuLocaleFormatter by
      lazy(LazyThreadSafetyMode.PUBLICATION) { IcuLocaleFormatter() }

    /**
     * Called on demand from the native Rust `StateStore` the first time a locale-formatted
     * expression (`formatNumber`, `formatDateTime`, `formatRelativeTime`, `formatList`, or
     * `bumpLocaleGeneration`) is evaluated, avoiding `IcuLocaleFormatter` class loading and JNI
     * method-ID reflection during cold start when a screen uses no ICU formatting.
     */
    @JvmStatic
    @Keep
    fun obtainDefaultLocaleFormatter(): AetherLocaleFormatter = DEFAULT_ICU_LOCALE_FORMATTER
  }
}

/** Represents a single state variable change packet. Replaces the UniFFI generated record. */
data class StateChange(val key: String, val value: String)

/** Evaluated push notification tap or foreground payload (`STATE_SEMANTICS.md` §25). */
data class NotificationTapOutcome(
  val decision: String,
  val id: String,
  val route: String,
  val fullRoute: String,
  val paramsJson: String,
  val channel: String,
  val title: String,
  val body: String,
) {
  companion object {
    val INVALID =
      NotificationTapOutcome(
        decision = "invalid_payload",
        id = "",
        route = "",
        fullRoute = "",
        paramsJson = "{}",
        channel = "",
        title = "",
        body = "",
      )
  }
}

/** Represents a Boa sandbox or rendering engine error. */
data class ViewportError(val type: ViewportErrorType, val message: String)

enum class ViewportErrorType {
  SANDBOX_OOM,
  SANDBOX_TIMEOUT,
  SANDBOX_SCRIPT_ERROR,
  GENERIC_ERROR,
}
