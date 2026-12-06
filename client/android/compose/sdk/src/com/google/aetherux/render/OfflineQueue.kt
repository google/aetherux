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

package com.google.aetherux.render

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.util.Base64
import java.io.File
import java.net.URI
import java.net.URL
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * The server actions an app queues while offline (`AppPolicy.offline` in `repository_bundle.proto`,
 * `offline.queue` in `aether_app_config.json`), read only from the compiled bundle the app ships
 * ([fromBundle]) (`STATE_SEMANTICS.md` §6a).
 */
data class OfflinePolicy(
  /** Path patterns: `/api/todos` exactly, or `/api/todos/` and below for `/api/todos/` + `*`. */
  val queue: List<String> = emptyList()
) {
  /** Whether the app queues any action. */
  val enabled: Boolean
    get() = queue.isNotEmpty()

  /** Whether an action to [path] (a URL path, no query) is queued while offline. */
  fun matchesPath(path: String): Boolean = queue.any { p ->
    if (p.endsWith("*")) path.startsWith(p.dropLast(1)) else path == p
  }

  companion object {
    /** Nothing is queued (the default until configured from the shipped bundle). */
    @JvmField val CLOSED = OfflinePolicy()

    /** Decodes the `OfflinePolicy` stamped into [bundleBytes], or [CLOSED] without one. */
    @JvmStatic
    fun fromBundle(bundleBytes: ByteArray): OfflinePolicy {
      val queue = LayoutCache.offlineQueueOf(bundleBytes)?.filterNotNull().orEmpty()
      return if (queue.isEmpty()) CLOSED else OfflinePolicy(queue)
    }
  }
}

/** One queued server action: the request exactly as it would have been sent. */
internal data class OfflineQueuedAction(
  /** Unique; sent as `Idempotency-Key` on every attempt. */
  val id: String,
  /** The resolved URL as sent. */
  val url: String,
  val method: String,
  val headers: Map<String, String>,
  val body: ByteArray?,
  /** `ServerActionParams.auth`. */
  val endpointAuth: Int,
  /** Whether the dispatching route was trusted: a replay keeps its credentials rule (§22). */
  val trusted: Boolean,
  /** The app's server when it was dispatched (credential attachment, §22). */
  val appBaseUrl: String?,
  /** The dispatching route's path: the reply's state applies only while it is shown. */
  val route: String,
  /** The rollback frame of its optimistic entity edit, unique to this entry. */
  val rollbackId: String?,
  val createdAt: Long,
  /** Replies that asked to retry (5xx, 408, 425, 429, 401). */
  val attempts: Int = 0,
  /** The signed-in account's id when it was queued; empty when signed out or without auth. */
  val account: String = "",
) {
  /** The entry as a JSON object ([Json]); the body is base64. */
  fun toJsonValue(): Map<String, Any?> =
    linkedMapOf<String, Any?>(
        "id" to id,
        "url" to url,
        "method" to method,
        "headers" to headers,
        "body" to body?.let { Base64.encodeToString(it, Base64.NO_WRAP) },
        "endpointAuth" to endpointAuth,
        "trusted" to trusted,
        "appBaseUrl" to appBaseUrl,
        "route" to route,
        "rollbackId" to rollbackId,
        "createdAt" to createdAt,
        "attempts" to attempts,
        "account" to account,
      )
      .filterValues { it != null }

  override fun equals(other: Any?): Boolean = other is OfflineQueuedAction && other.id == id

  override fun hashCode(): Int = id.hashCode()

  companion object {
    /** An entry read back from [toJsonValue]'s form, or null when it is not one. */
    fun fromJsonValue(value: Any?): OfflineQueuedAction? {
      val o = value as? Map<*, *> ?: return null
      fun str(key: String): String = o[key] as? String ?: ""
      fun num(key: String): Long = (o[key] as? JsonNumber)?.raw?.toDoubleOrNull()?.toLong() ?: 0L
      val id = str("id")
      val url = str("url")
      val method = str("method")
      if (id.isEmpty() || url.isEmpty() || method.isEmpty()) return null
      val headers = LinkedHashMap<String, String>()
      (o["headers"] as? Map<*, *>)?.forEach { (k, v) ->
        if (k is String && v is String) headers[k] = v
      }
      val body =
        (o["body"] as? String)?.let {
          runCatching { Base64.decode(it, Base64.NO_WRAP) }.getOrNull()
        }
      return OfflineQueuedAction(
        id = id,
        url = url,
        method = method,
        headers = headers,
        body = body,
        endpointAuth = num("endpointAuth").toInt(),
        trusted = o["trusted"] == true,
        appBaseUrl = str("appBaseUrl").ifEmpty { null },
        route = str("route"),
        rollbackId = str("rollbackId").ifEmpty { null },
        createdAt = num("createdAt"),
        attempts = num("attempts").toInt(),
        account = str("account"),
      )
    }
  }
}

/**
 * The Android offline action queue (`STATE_SEMANTICS.md` §6a), the same contract as the web
 * runtime's (`plugins/rpc.ts`, `outbox.ts`).
 *
 * A same-origin HTTP server action whose path the app lists in `offline.queue` and whose request
 * fails before any response arrives is kept here, as the exact request, instead of failing: its
 * optimistic edits stay applied and neither `error_state_key` nor `on_error` / `on_success` run.
 * The queue lives in the app's no-backup files (it survives a restart) and is sent oldest first
 * when a network becomes available, when the host [configure]s it, or on [flushAsync] (hosts call
 * it from `onResume`), each request with an `Idempotency-Key` that stays the same across attempts:
 * a 2xx commits the edit; no response, 401, 408, 425, 429 or 5xx keeps it and stops (after
 * [MAX_REPLAY_ATTEMPTS] such replies it is rejected); any other status rejects it: the entity edit
 * is rolled back and `sys.offline.rejected` = `{url, status}`. `sys.offline.pending` holds the
 * queue's length. Each entry remembers the signed-in account it was queued under: once another
 * account (or none) signs in, it is discarded and its edit rolled back ([onAuthSnapshot]).
 */
object OfflineQueue {
  /** Most queued actions; one more is refused (the action fails as offline). */
  const val MAX_ENTRIES = 200

  /** Replies asking to retry after which a queued action is given up. */
  const val MAX_REPLAY_ATTEMPTS = 5

  internal const val FILE_NAME = "aether_offline_actions.json"
  internal const val KEY_PENDING = "sys.offline.pending"
  internal const val KEY_REJECTED = "sys.offline.rejected"

  /** The app's policy; [OfflinePolicy.CLOSED] queues nothing. */
  @Volatile var policy: OfflinePolicy = OfflinePolicy.CLOSED

  @Volatile private var storageDir: File? = null
  @Volatile private var boundStateStore: StateStore? = null
  @Volatile private var currentRoute: (() -> String?)? = null
  @Volatile private var networkCallback: ConnectivityManager.NetworkCallback? = null
  @Volatile private var connectivity: ConnectivityManager? = null

  /** Rejection listeners (the native counterpart of web's `aether:offline_action_rejected`). */
  @Volatile var onRejected: ((path: String, status: Int) -> Unit)? = null

  private val fileLock = Any()

  /** Bumped by [clear]: a drain that started before an account change stops sending. */
  @Volatile private var generation = 0

  /** The signed-in account's id (empty when signed out or without auth), from [onAuthSnapshot]. */
  @Volatile private var currentAccount = ""

  /** Whether an auth snapshot has resolved [currentAccount] in this process. */
  @Volatile private var accountResolved = false

  /** Entries in the stored queue as of the last read or write under [fileLock]. */
  @Volatile private var storedCount = 0
  private val drainMutex = Mutex()
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

  /** Test seam: whether the device has a network; production asks [ConnectivityManager]. */
  @Volatile internal var isOnlineOverrideForTest: (() -> Boolean)? = null

  /**
   * Binds the queue to the app: [policy] from the shipped bundle ([OfflinePolicy.fromBundle]),
   * [stateStore] for `sys.offline.*` and the queued edits, and [currentRoute], the path of the
   * route on screen (a replayed reply's state applies only while its route is shown; without it,
   * always). Publishes `sys.offline.pending`, sends the queue if online, and sends it again
   * whenever a network becomes available.
   */
  fun configure(
    context: Context,
    policy: OfflinePolicy,
    stateStore: StateStore,
    currentRoute: (() -> String?)? = null,
  ) {
    this.policy = policy
    val app = context.applicationContext ?: context
    storageDir = app.noBackupFilesDir
    boundStateStore = stateStore
    this.currentRoute = currentRoute
    // Signed in before the queue was bound: entries of another account go now.
    if (accountResolved) {
      val account = currentAccount
      dropEntries { it.account != account }
    }
    val pending = readEntries().size
    if (policy.enabled || pending > 0) publishPending(stateStore)
    registerNetworkCallback(app)
    flushAsync()
  }

  /** Detaches [stateStore] when its owning Activity is destroyed. */
  fun unbind(stateStore: StateStore) {
    if (boundStateStore !== stateStore) return
    boundStateStore = null
    currentRoute = null
    val cb = networkCallback
    networkCallback = null
    if (cb != null) runCatching { connectivity?.unregisterNetworkCallback(cb) }
  }

  private fun registerNetworkCallback(context: Context) {
    if (networkCallback != null) return
    val cm =
      context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
    val cb =
      object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
          flushAsync()
        }
      }
    // Needs ACCESS_NETWORK_STATE; without it the queue still drains on configure / flushAsync.
    val registered =
      runCatching {
          cm.registerNetworkCallback(
            NetworkRequest.Builder()
              .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
              .build(),
            cb,
          )
        }
        .isSuccess
    if (registered) {
      connectivity = cm
      networkCallback = cb
    }
  }

  private fun isOnline(): Boolean {
    isOnlineOverrideForTest?.let {
      return it()
    }
    val cm = connectivity ?: return true
    return runCatching {
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
      }
      .getOrDefault(true)
  }

  /**
   * Whether a failed action is queued: an HTTP (not gRPC) action outside a foreign origin's
   * session, with a body-carrying method, to the app's own server ([appBaseUrl]'s origin) at a path
   * the app lists.
   */
  internal fun isQueueable(
    resolvedUrl: String,
    appBaseUrl: String?,
    method: String,
    isGrpc: Boolean,
    inSession: Boolean,
  ): Boolean {
    val p = policy
    if (!p.enabled || isGrpc || inSession || storageDir == null) return false
    if (method == "GET" || method == "HEAD") return false
    val target = runCatching { URI(resolvedUrl) }.getOrNull() ?: return false
    val base = appBaseUrl?.let { runCatching { URI(it) }.getOrNull() } ?: return false
    if (!sameOrigin(target, base)) return false
    return p.matchesPath(target.rawPath.orEmpty().ifEmpty { "/" })
  }

  private fun sameOrigin(a: URI, b: URI): Boolean {
    fun port(u: URI): Int =
      if (u.port != -1) u.port
      else
        when (u.scheme?.lowercase()) {
          "https" -> 443
          "http" -> 80
          else -> -1
        }
    return a.scheme.equals(b.scheme, ignoreCase = true) &&
      a.host != null &&
      a.host.equals(b.host, ignoreCase = true) &&
      port(a) == port(b)
  }

  /**
   * Keeps a request the device could not send. [rollbackId] is the action's compiled rollback id;
   * its pending entity frame moves to one unique to this entry, so a second dispatch of the same
   * action starts a frame of its own. Returns false (the caller fails the action as in §6) when the
   * queue is full or could not be written.
   */
  internal suspend fun enqueue(
    url: String,
    method: String,
    headers: Map<String, String>,
    body: ByteArray?,
    endpointAuth: Int,
    trusted: Boolean,
    appBaseUrl: String?,
    route: String,
    rollbackId: String?,
    stateStore: StateStore,
  ): Boolean {
    val id = UUID.randomUUID().toString()
    val entryRollbackId =
      if (!rollbackId.isNullOrEmpty()) {
        val renamed = "$rollbackId#$id"
        if (
          withContext(Dispatchers.Main) { stateStore.renameEntityMutation(rollbackId, renamed) }
        ) {
          renamed
        } else {
          null
        }
      } else {
        null
      }
    val entry =
      OfflineQueuedAction(
        id = id,
        url = url,
        method = method,
        headers = headers,
        body = body,
        endpointAuth = endpointAuth,
        trusted = trusted,
        appBaseUrl = appBaseUrl,
        route = route,
        rollbackId = entryRollbackId,
        createdAt = System.currentTimeMillis(),
        account = currentAccount,
      )
    val count =
      synchronized(fileLock) {
        val list = readEntriesLocked()
        if (list.size >= MAX_ENTRIES) return@synchronized -1
        list.add(entry)
        if (writeEntriesLocked(list)) list.size else -1
      }
    if (count < 0) {
      if (entryRollbackId != null && rollbackId != null) {
        withContext(Dispatchers.Main) {
          stateStore.renameEntityMutation(entryRollbackId, rollbackId)
        }
      }
      return false
    }
    withContext(Dispatchers.Main) { publishPending(stateStore) }
    Log.i("Offline: queued a $method action for replay")
    return true
  }

  /** Sends the queue in the background (see [flush]). */
  fun flushAsync(): Job = scope.launch { flush() }

  /**
   * Sends the queued actions in order while the device is online. Stops at the first one that
   * cannot be sent yet (no response, or a reply asking to retry), so later actions never overtake
   * it. One drain runs at a time.
   */
  suspend fun flush() {
    if (!isOnline()) return
    val store = boundStateStore ?: return
    drainMutex.withLock {
      val startGeneration = generation
      for (entry in readEntries()) {
        if (boundStateStore !== store || generation != startGeneration) return
        when (val outcome = replay(entry, store)) {
          is ReplayOutcome.Retry -> {
            updateEntries { list ->
              list.map { if (it.id == entry.id) it.copy(attempts = outcome.attempts) else it }
            }
            break
          }
          else -> updateEntries { list -> list.filter { it.id != entry.id } }
        }
      }
      withContext(Dispatchers.Main) { publishPending(store) }
    }
  }

  private sealed class ReplayOutcome {
    object Sent : ReplayOutcome()

    data class Retry(val attempts: Int) : ReplayOutcome()

    object Rejected : ReplayOutcome()
  }

  private fun isRetryableStatus(status: Int): Boolean =
    status == 401 || status == 408 || status == 425 || status == 429 || status >= 500

  private suspend fun replay(entry: OfflineQueuedAction, store: StateStore): ReplayOutcome {
    val status: Int
    val contentType: String?
    val bytes: ByteArray
    try {
      val url = URL(entry.url)
      val hasBody = entry.body != null
      val conn =
        Auth.openAuthorized(
          url = entry.url,
          kind = AuthRequestKind.SERVER_ACTION,
          appBaseUrl = entry.appBaseUrl,
          trusted = entry.trusted,
          endpointAuth = entry.endpointAuth,
          open = {
            urlConnectionFactory(url).apply {
              requestMethod = entry.method
              if (hasBody) doOutput = true
              for ((k, v) in entry.headers) setRequestProperty(k, v)
              setRequestProperty("Idempotency-Key", entry.id)
              if (!entry.trusted) useCaches = false
            }
          },
          send = { conn -> entry.body?.let { b -> conn.outputStream.use { it.write(b) } } },
        )
      status = conn.responseCode
      contentType = conn.contentType
      bytes =
        if (status in 200..299 && status != 204) {
          runCatching { conn.inputStream?.use { it.readBytes() } ?: ByteArray(0) }
            .getOrDefault(ByteArray(0))
        } else {
          ByteArray(0)
        }
      conn.disconnect()
    } catch (e: kotlinx.coroutines.CancellationException) {
      throw e
    } catch (e: Exception) {
      Log.v { "Offline: replay got no response (${networkErrorKind(e)})" }
      return ReplayOutcome.Retry(entry.attempts)
    }
    if (status in 200..299) {
      withContext(Dispatchers.Main) {
        store.beginBatch()
        try {
          entry.rollbackId?.let { store.commitEntityMutation(it) }
          if (bytes.isNotEmpty() && isOnDispatchingRoute(entry.route)) {
            // Still on the dispatching route: its state envelope applies, under its trust.
            applyServerActionResponse(contentType, bytes, null, "", store, entry.trusted)
          }
        } finally {
          store.commitBatch()
        }
      }
      return ReplayOutcome.Sent
    }
    if (isRetryableStatus(status) && entry.attempts + 1 < MAX_REPLAY_ATTEMPTS) {
      return ReplayOutcome.Retry(entry.attempts + 1)
    }
    // A final answer (409, 412, 422, ...): the edit never happened.
    val path = runCatching { URI(entry.url).rawPath }.getOrNull().orEmpty()
    withContext(Dispatchers.Main) {
      store.beginBatch()
      try {
        entry.rollbackId?.let { store.rollbackEntityMutation(it) }
        store.setState(KEY_REJECTED, Json.stringify(linkedMapOf("url" to path, "status" to status)))
      } finally {
        store.commitBatch()
      }
      runCatching { onRejected?.invoke(path, status) }
    }
    Log.i(
      "Offline: a queued ${entry.method} was rejected with HTTP $status; its edit was rolled back"
    )
    return ReplayOutcome.Rejected
  }

  private fun isOnDispatchingRoute(route: String): Boolean {
    val provider = currentRoute ?: return true
    val current = runCatching { provider() }.getOrNull() ?: return true
    return normalizeRoute(current) == normalizeRoute(route)
  }

  private fun normalizeRoute(route: String): String =
    route.substringBefore('#').substringBefore('?').trimEnd('/').ifEmpty { "/" }

  /**
   * Follows the signed-in account (`Auth.syncToStateStore`, §22): once a resolved [status]
   * (`"signed_in"` / `"signed_out"`) names another account than an entry was queued under, that
   * entry is discarded and its edit rolled back, since a queued request must never be sent under
   * another account. An `"unknown"` status is a hold and changes nothing.
   */
  fun onAuthSnapshot(status: String, accountId: String?) {
    if (status != "signed_in" && status != "signed_out") return
    val account = if (status == "signed_in") accountId.orEmpty() else ""
    currentAccount = account
    accountResolved = true
    dropEntries { it.account != account }
  }

  /**
   * Discards every queued action and rolls back their edits (a host's sign-out or data reset): a
   * queued request must never be sent under another account.
   */
  fun clear() {
    dropEntries { true }
  }

  private fun dropEntries(predicate: (OfflineQueuedAction) -> Boolean) {
    val dropped =
      synchronized(fileLock) {
        val list = readEntriesLocked()
        val gone = list.filter(predicate)
        if (gone.isEmpty()) return@synchronized gone
        generation++
        writeEntriesLocked(list.filterNot(predicate))
        gone
      }
    if (dropped.isEmpty()) return
    val store = boundStateStore ?: return
    store.beginBatch()
    try {
      for (e in dropped) e.rollbackId?.let { store.rollbackEntityMutation(it) }
    } finally {
      store.commitBatch()
    }
    publishPending(store)
  }

  /** How many actions wait in the queue. */
  fun pendingCount(): Int = readEntries().size

  /**
   * Writes the queue's size *as it is now* to `sys.offline.pending`. Writers publish after they
   * leave [fileLock] (most of them by hopping to the main thread), so a count computed before the
   * hop could land after a newer one: a drain that read an empty queue while an action was being
   * queued published 0 after the enqueue published 1, and the key stayed at 0 with an action
   * waiting. Reading the size at publish time makes the last publish carry the last write.
   */
  private fun publishPending(store: StateStore) {
    store.setState(KEY_PENDING, storedCount.toString())
  }

  internal fun readEntries(): List<OfflineQueuedAction> =
    synchronized(fileLock) { readEntriesLocked() }

  private fun updateEntries(transform: (List<OfflineQueuedAction>) -> List<OfflineQueuedAction>) {
    synchronized(fileLock) { writeEntriesLocked(transform(readEntriesLocked()).toMutableList()) }
  }

  private fun readEntriesLocked(): MutableList<OfflineQueuedAction> {
    val dir = storageDir ?: return mutableListOf<OfflineQueuedAction>().also { storedCount = 0 }
    val file = File(dir, FILE_NAME)
    if (!file.exists()) return mutableListOf<OfflineQueuedAction>().also { storedCount = 0 }
    return runCatching {
        val list = Json.parse(file.readText(Charsets.UTF_8)).getOrThrow() as List<*>
        list.mapNotNullTo(ArrayList(list.size), OfflineQueuedAction::fromJsonValue)
      }
      .getOrElse {
        Log.w("Offline: unreadable queue discarded")
        mutableListOf()
      }
      .also { storedCount = it.size }
  }

  private fun writeEntriesLocked(list: List<OfflineQueuedAction>): Boolean {
    val dir = storageDir ?: return false
    return runCatching {
        val file = File(dir, FILE_NAME)
        if (list.isEmpty()) {
          file.delete()
          return@runCatching
        }
        val tmp = File(dir, "$FILE_NAME.tmp")
        tmp.writeText(Json.stringify(list.map { it.toJsonValue() }), Charsets.UTF_8)
        if (!tmp.renameTo(file)) {
          file.delete()
          check(tmp.renameTo(file)) { "rename failed" }
        }
      }
      .onFailure { Log.w("Offline: could not write the queue: ${it.message}") }
      .onSuccess { storedCount = list.size }
      .isSuccess
  }

  /** Forgets the binding and the stored queue (tests). */
  internal fun resetForTest() {
    synchronized(fileLock) { storageDir?.let { File(it, FILE_NAME).delete() } }
    policy = OfflinePolicy.CLOSED
    boundStateStore = null
    currentRoute = null
    storageDir = null
    onRejected = null
    isOnlineOverrideForTest = null
    currentAccount = ""
    accountResolved = false
    storedCount = 0
    val cb = networkCallback
    networkCallback = null
    if (cb != null) runCatching { connectivity?.unregisterNetworkCallback(cb) }
    connectivity = null
  }
}
