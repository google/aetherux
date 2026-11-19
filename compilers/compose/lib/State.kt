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

// Aether-only state hooks: persistent and system state, remote queries, normalized entities,
// agent tools, MCP App guest state, and the auth / notifications / media / dialog handles.
// Local UI state is stock Compose (`remember { mutableStateOf(...) }`, `rememberSaveable`).

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.ProvidableCompositionLocal
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf

// =========================================================================
// PERSISTENT & SYSTEM STATE
// =========================================================================

/** State that survives navigation for the browser tab / app session (`sessionStorage`). */
@Composable
fun <T> rememberSessionState(key: String, default: T): MutableState<T> =
  remember(key) { mutableStateOf(default) }

/**
 * A nullable session value with no default (`@SceneStorage("id") var id: String?`): reads or writes
 * `session.<key>` without seeding an initial value.
 */
@Composable
fun <T : Any> rememberSessionState(key: String): MutableState<T?> =
  remember(key) { mutableStateOf(null) }

/** State persisted across launches on the device (`localStorage` / DataStore / UserDefaults). */
@Composable
fun <T> rememberStorageState(key: String, default: T): MutableState<T> =
  remember(key) { mutableStateOf(default) }

/** A nullable persistent value with no default: reads or writes `storage.<key>` without seeding. */
@Composable
fun <T : Any> rememberStorageState(key: String): MutableState<T?> =
  remember(key) { mutableStateOf(null) }

/** Alias of [rememberStorageState]. */
@Composable
fun <T> rememberPersistentState(key: String, default: T): MutableState<T> =
  rememberStorageState(key, default)

/**
 * A read-only system value: `"theme"` (`"light"` | `"dark"`), `"locale"`, `"dir"`, `"online"`,
 * `"reducedMotion"`, ...
 */
@Composable fun rememberSystemState(key: String): String = ""

/** The value of an experiment flag for this user. */
@Composable fun <T> rememberExperiment(flagName: String, defaultValue: T): T = defaultValue

/** The platform and locale facts `LocalAetherSys.current` exposes. */
data class AetherSys(
  val locale: String = "en",
  val deviceLocale: String = "en-US",
  val dir: String = "ltr",
  val theme: String = "light",
  val platform: String = "web",
  val online: Boolean = true,
  val reducedMotion: Boolean = false,
)

/** System facts: `val sys = LocalAetherSys.current` -> `sys.locale`, `sys.dir`, ... */
val LocalAetherSys: ProvidableCompositionLocal<AetherSys> = staticCompositionLocalOf { AetherSys() }

/** Build-time environment values (`aether_app_config.json` `env`). */
val LocalAetherEnv: ProvidableCompositionLocal<Map<String, String>> = staticCompositionLocalOf {
  emptyMap()
}

// =========================================================================
// REMOTE QUERIES
// =========================================================================

/** Atomic edits to a query's cached list, applied optimistically on every platform. */
class QueryMutate internal constructor(val queryId: String) {
  fun append(value: Map<String, Any?>) {}

  fun prepend(value: Map<String, Any?>) {}

  fun update(id: String, value: Map<String, Any?>) {}

  fun remove(id: String) {}

  fun set(value: List<Map<String, Any?>>) {}
}

/** The status of a query: `val (data, meta) = rememberQuery(...)`. */
class QueryMeta
internal constructor(
  val id: String,
  val loading: Boolean = false,
  val error: String? = null,
  val mutate: QueryMutate = QueryMutate(id),
) {
  /** Fetches the resource again, bypassing the cache. */
  fun refetch() {}

  /** Loads the next page of a cursor-paginated query. */
  fun fetchNextPage() {}
}

/** A query's JSON payload and its status. */
class QueryHandle internal constructor(val data: Any?, val meta: QueryMeta) {
  operator fun component1(): Any? = data

  operator fun component2(): QueryMeta = meta
}

/** The options of the builder form of [rememberQuery]. */
class QueryBuilder internal constructor() {
  var fetchUrl: String = ""
  var staleTimeMs: Long = 0L
  var revalidateOnFocus: Boolean = false
  var tags: List<String> = emptyList()
  var appendKey: String = ""
  var cursorKey: String = ""
  var maxRetries: Int = 0
  var retryBackoffMs: Long = 1000L
  var enabled: Boolean = true
}

/** Fetches `fetchUrl` as JSON into the shared resource cache entry `id`. */
@Composable
fun rememberQuery(id: String, fetchUrl: String, staleTimeMs: Long = 0L): QueryHandle =
  remember(id) { QueryHandle(null, QueryMeta(id)) }

/** The builder form: `rememberQuery("feed") { fetchUrl = "/api/feed"; staleTimeMs = 60_000 }`. */
@Composable
fun rememberQuery(id: String, block: QueryBuilder.() -> Unit): QueryHandle =
  remember(id) { QueryHandle(null, QueryMeta(id)) }

/** Alias of [rememberQuery]. */
@Composable
fun useQuery(id: String, fetchUrl: String, staleTimeMs: Long = 0L): QueryHandle =
  rememberQuery(id, fetchUrl, staleTimeMs)

// =========================================================================
// NORMALIZED ENTITIES
// =========================================================================

/** Writes fields of one entity: `updateProduct(mapOf("price" to 9.99), rollbackId = "save")`. */
class EntityUpdater internal constructor(val entityType: String, val id: String) {
  operator fun invoke(fields: Map<String, Any?>, rollbackId: String = "") {}
}

/** Removes one entity from the normalized cache. */
class EntityRemover internal constructor(val entityType: String, val id: String) {
  operator fun invoke(rollbackId: String = "") {}
}

/** One normalized entity: `val (product, updateProduct, removeProduct) = rememberEntity(...)`. */
class EntityHandle
internal constructor(val data: Map<String, Any?>, val entityType: String, val id: String) {
  operator fun component1(): Map<String, Any?> = data

  operator fun component2(): EntityUpdater = EntityUpdater(entityType, id)

  operator fun component3(): EntityRemover = EntityRemover(entityType, id)
}

/** The status of an entity set: `val (rows, meta) = rememberEntitySet(...)`. */
class EntitySetMeta
internal constructor(
  val loading: Boolean = false,
  val error: String? = null,
  val hasNextPage: Boolean = false,
) {
  fun refetch() {}

  fun fetchNextPage() {}
}

/**
 * The rows an entity set fetched, in order (each a field map: `row["id"]`, `row["title"]`), and its
 * status.
 */
class EntitySetHandle
internal constructor(val rows: List<Map<String, Any?>>, val meta: EntitySetMeta) {
  operator fun component1(): List<Map<String, Any?>> = rows

  operator fun component2(): EntitySetMeta = meta
}

/** Reads one entity of `entityType` from the normalized cache. */
@Composable
fun rememberEntity(
  entityType: String,
  id: String = "",
  options: Map<String, Any?> = emptyMap(),
): EntityHandle = remember(entityType, id) { EntityHandle(emptyMap(), entityType, id) }

/** Alias of [rememberEntity]. */
@Composable
fun useEntity(entityType: String, id: String = ""): EntityHandle = rememberEntity(entityType, id)

/** Fetches a list of entities into the normalized cache and returns their rows. */
@Composable
fun rememberEntitySet(
  setId: String,
  fetchUrl: String,
  entityType: String,
  staleTimeMs: Long = 0L,
): EntitySetHandle = remember(setId) { EntitySetHandle(emptyList(), EntitySetMeta()) }

/** Alias of [rememberEntitySet]. */
@Composable
fun useEntitySet(
  setId: String,
  fetchUrl: String,
  entityType: String,
  staleTimeMs: Long = 0L,
): EntitySetHandle = rememberEntitySet(setId, fetchUrl, entityType, staleTimeMs)

// =========================================================================
// AGENT TOOLS
// =========================================================================

/**
 * Declares an agent-callable tool (`UIScreen.agent_tools`): WebMCP on the web, AppFunctions on
 * Android, App Intents on iOS. With `form`, the tool fills and submits that form; otherwise
 * `execute` runs with the call's arguments and its return value is the tool result.
 */
@Composable
fun rememberTool(
  name: String,
  description: String = "",
  title: String = "",
  parameters: Map<String, ToolParam> = emptyMap(),
  form: String? = null,
  autoSubmit: Boolean = false,
  available: Boolean = true,
  readOnly: Boolean = false,
  consequential: Boolean = false,
  untrustedContent: Boolean = false,
  exposedTo: List<String> = emptyList(),
  scope: ToolScope = ToolScope.Foreground,
  execute: ((args: Map<String, Any?>) -> Any?)? = null,
) {}

/** Alias of [rememberTool]. */
@Composable
fun useTool(
  name: String,
  description: String = "",
  title: String = "",
  parameters: Map<String, ToolParam> = emptyMap(),
  form: String? = null,
  autoSubmit: Boolean = false,
  available: Boolean = true,
  readOnly: Boolean = false,
  consequential: Boolean = false,
  untrustedContent: Boolean = false,
  exposedTo: List<String> = emptyList(),
  scope: ToolScope = ToolScope.Foreground,
  execute: ((args: Map<String, Any?>) -> Any?)? = null,
) {}

// =========================================================================
// MCP APP GUEST STATE
// =========================================================================

/** What the MCP host passed this app: `val guest = rememberMcpApp()` (or the global [mcp]). */
class McpAppGuestState internal constructor() {
  val input: Map<String, Any?> = emptyMap()
  val result: Map<String, Any?> = emptyMap()
  val hostContext: Map<String, Any?> = emptyMap()
  val active: Boolean = false
  val isStreaming: Boolean = false
  val cancelled: Boolean = false
}

/** The MCP App guest state, readable anywhere in a screen. */
val mcp: McpAppGuestState = McpAppGuestState()

@Composable fun rememberMcpApp(): McpAppGuestState = mcp

/** Alias of [rememberMcpApp]. */
@Composable fun useMcpApp(): McpAppGuestState = mcp

// =========================================================================
// AUTH & NOTIFICATIONS
// =========================================================================

/** The signed-in account (`sys.auth.account`). */
class AuthAccount
internal constructor(
  val id: String = "",
  val email: String = "",
  val displayName: String = "",
  val avatarUrl: String = "",
)

/** `val (status, account, accounts) = rememberAuth()`, plus the sign-in actions. */
class AuthHandle
internal constructor(
  /** `"signedOut"`, `"signingIn"`, `"signedIn"` or `"error"`. */
  val status: String = "signedOut",
  val account: AuthAccount = AuthAccount(),
  val accounts: List<AuthAccount> = emptyList(),
) {
  operator fun component1(): String = status

  operator fun component2(): AuthAccount = account

  operator fun component3(): List<AuthAccount> = accounts

  fun signIn(
    loginHint: String = "",
    onSuccess: (() -> Unit)? = null,
    onError: ((AuthError) -> Unit)? = null,
  ) {}

  fun signOut(onSuccess: (() -> Unit)? = null, onError: ((AuthError) -> Unit)? = null) {}

  fun switchAccount(
    accountId: String,
    onSuccess: (() -> Unit)? = null,
    onError: ((AuthError) -> Unit)? = null,
  ) {}

  fun refresh(onSuccess: (() -> Unit)? = null, onError: ((AuthError) -> Unit)? = null) {}
}

@Composable fun rememberAuth(): AuthHandle = remember { AuthHandle() }

/** Alias of [rememberAuth]. */
@Composable fun useAuth(): AuthHandle = rememberAuth()

/** `val (permission, registered) = rememberNotifications()`, plus the push actions. */
class NotificationsHandle
internal constructor(
  /** `"default"`, `"granted"` or `"denied"`. */
  val permission: String = "default",
  val registered: Boolean = false,
) {
  operator fun component1(): String = permission

  operator fun component2(): Boolean = registered

  fun requestPermission(
    onSuccess: (() -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}

  fun register(onSuccess: (() -> Unit)? = null, onError: ((ActionError) -> Unit)? = null) {}

  fun unregister(onSuccess: (() -> Unit)? = null, onError: ((ActionError) -> Unit)? = null) {}
}

@Composable fun rememberNotifications(): NotificationsHandle = remember { NotificationsHandle() }

/** Alias of [rememberNotifications]. */
@Composable fun useNotifications(): NotificationsHandle = rememberNotifications()

// =========================================================================
// MEDIA, DIALOG & ROUTER HANDLES
// =========================================================================

/** Controls the `Video` / `Audio` whose `id` is `nodeId`. */
class MediaController internal constructor(val nodeId: String) {
  fun play() {}

  fun pause() {}

  fun togglePlay() {}

  fun stop() {}

  fun seek(seconds: Float) {}

  fun seekBy(deltaSeconds: Float) {}

  fun setMuted(muted: Boolean) {}

  fun toggleMute() {}

  fun setVolume(volume: Float) {}

  fun setPlaybackRate(rate: Float) {}

  fun enterFullscreen() {}

  fun exitFullscreen() {}

  fun toggleFullscreen() {}

  fun enterPip() {}

  fun exitPip() {}

  fun requestRemotePlayback() {}
}

@Composable
fun rememberVideo(nodeId: String): MediaController = remember(nodeId) { MediaController(nodeId) }

@Composable
fun rememberAudio(nodeId: String): MediaController = remember(nodeId) { MediaController(nodeId) }

/** Alias of [rememberVideo]. */
@Composable fun useVideo(nodeId: String): MediaController = rememberVideo(nodeId)

/** Alias of [rememberAudio]. */
@Composable fun useAudio(nodeId: String): MediaController = rememberAudio(nodeId)

/** Opens and closes the dialog whose `id` is `nodeId`. */
class DialogController internal constructor(val nodeId: String) {
  fun open() {}

  fun showModal() {}

  fun close() {}
}

@Composable
fun rememberDialog(nodeId: String): DialogController = remember(nodeId) { DialogController(nodeId) }

/** Alias of [rememberDialog]. */
@Composable fun useDialog(nodeId: String): DialogController = rememberDialog(nodeId)

/** Page-level navigation between screens (embedded routes use stock `NavHost`). */
class Router internal constructor() {
  fun navigate(route: String, replace: Boolean = false) {}

  fun push(route: String) {}

  fun replace(route: String) {}

  fun back() {}
}

@Composable fun rememberRouter(): Router = remember { Router() }

/** Alias of [rememberRouter]. */
@Composable fun useRouter(): Router = rememberRouter()
