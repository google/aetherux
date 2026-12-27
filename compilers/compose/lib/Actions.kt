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

// Aether-only host actions, called from event lambdas (`onClick = { navigate("/cart") }`).
// Each lowers to a typed `Command`; state changes are plain Kotlin assignments (`count += 1`).

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

// =========================================================================
// NAVIGATION
// =========================================================================

/**
 * Navigates to another screen of the app. `prefetch` is `"eager"`, `"viewport"`, `"hover"` or
 * `"none"`; `transition` names a screen transition (`"slide"`, `"fade"`, ...).
 */
fun navigate(
  route: String,
  prefetch: String? = null,
  replace: Boolean = false,
  transition: String? = null,
) {}

/** Moves `delta` entries through the history stack (`-1` is back). */
fun navigate(delta: Int) {}

/** Returns to the previous screen. */
fun back() {}

// =========================================================================
// FOCUS, SCROLL & CLASSES
// =========================================================================

/** Focuses the node whose `Modifier.id` is `nodeId`. */
fun focus(nodeId: String, selectAll: Boolean = false) {}

/** Removes focus from the node whose `Modifier.id` is `nodeId`. */
fun blur(nodeId: String) {}

/** Scrolls the node whose `Modifier.id` is `nodeId` into view. */
fun scrollIntoView(nodeId: String, animated: Boolean = true, alignBlock: String = "start") {}

/** Scrolls the scroll container `nodeId` to an absolute offset (dp). */
fun scrollTo(nodeId: String, x: Float = 0f, y: Float = 0f, animated: Boolean = true) {}

/** Scrolls the scroll container `nodeId` by a relative offset (dp). */
fun scrollBy(nodeId: String, x: Float = 0f, y: Float = 0f, animated: Boolean = true) {}

/** Adds or removes a stylesheet class on the node `nodeId`. */
fun toggleClass(nodeId: String, className: String, toggle: Boolean = true) {}

fun addClass(nodeId: String, className: String) {}

fun removeClass(nodeId: String, className: String) {}

/** Sets the document / window title. */
fun setTitle(title: String) {}

// =========================================================================
// DIALOGS
// =========================================================================

/** Shows a platform alert with one button. */
fun alert(
  message: String,
  title: String = "",
  confirmLabel: String = "",
  onConfirm: (() -> Unit)? = null,
) {}

/** Shows a platform confirmation with confirm and cancel buttons. */
fun confirm(
  message: String,
  title: String = "",
  confirmLabel: String = "",
  cancelLabel: String = "",
  onConfirm: (() -> Unit)? = null,
  onCancel: (() -> Unit)? = null,
) {}

// =========================================================================
// RESOURCES & SERVER ACTIONS
// =========================================================================

/** Fetches the resource cache entry `id` again (`force` bypasses `staleTimeMs`). */
fun fetchResource(id: String, force: Boolean = false) {}

/** Marks every cached resource whose tag matches `tagPattern` stale. */
fun invalidateResources(tagPattern: String) {}

/**
 * Posts `params` to a server action at `url`. `optimisticState` is applied immediately and rolled
 * back when the request fails and `rollbackOnError` is set.
 */
fun serverAction(
  url: String,
  params: Map<String, Any?> = emptyMap(),
  encType: String = "",
  optimisticState: Map<String, Any?>? = null,
  rollbackOnError: Boolean = true,
  rollbackId: String = "",
  onSuccess: ((Map<String, Any?>) -> Unit)? = null,
  onError: ((ActionError) -> Unit)? = null,
) {}

// =========================================================================
// DEVICE: HAPTICS, SHARE, CLIPBOARD, CAMERA
// =========================================================================

/**
 * Runs `action` once, `delayMs` after this event (a timer the screen cancels when it leaves).
 * Inside composition, a stock `LaunchedEffect` with `delay` does the same.
 */
fun delayed(delayMs: Long, action: () -> Unit) {}

/**
 * Wraps an event handler so it runs once events stop for `delayMs` (a search field's `onValueChange
 * = debounce({ query = it }, 300)`).
 */
fun <T> debounce(action: (T) -> Unit, delayMs: Long): (T) -> Unit = action

fun debounce(action: () -> Unit, delayMs: Long): () -> Unit = action

/** Wraps an event handler so it runs at most once every `intervalMs`. */
fun throttle(action: () -> Unit, intervalMs: Long): () -> Unit = action

fun <T> throttle(action: (T) -> Unit, intervalMs: Long): (T) -> Unit = action

/** Plays a haptic pattern (`"impactLight"`, `"impactMedium"`, `"success"`, `"warning"`, ...). */
fun haptic(pattern: String, durationMs: Int = 0, intensity: Float = 0f) {}

/** One file or image payload passed to [share]. */
data class ShareFile(
  val filename: String,
  val mimeType: String = "",
  val data: String = "",
  val url: String = "",
)

/** Opens the platform share sheet. */
fun share(
  title: String = "",
  url: String = "",
  text: String = "",
  dialogTitle: String = "",
  files: List<ShareFile> = emptyList(),
) {}

/** The system clipboard (`Aether.clipboard`). Stock `LocalClipboardManager` also works. */
object Clipboard {
  fun writeText(text: String) {}

  fun readText(onResult: (String) -> Unit) {}
}

/** The camera (`Aether.camera`). */
object Camera {
  fun scanQrCode(
    facing: String = "back",
    onSuccess: ((String) -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}

  fun capturePhoto(
    facing: String = "back",
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: ((String) -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}

  fun pickImage(
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: ((String) -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}

  fun requestPermission(
    onSuccess: (() -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}
}

// =========================================================================
// THE `Aether` HOST OBJECT
// =========================================================================

/** The MCP App guest bridge (`Aether.mcpApp`). */
object AetherMcpApp {
  fun callTool(name: String, args: Map<String, Any?> = emptyMap()) {}

  fun callServerTool(name: String, args: Map<String, Any?> = emptyMap()) {}

  fun sendMessage(content: String, role: String = "user") {}

  fun updateModelContext(context: Map<String, Any?>) {}

  fun openLink(url: String) {}

  fun requestDisplayMode(mode: McpAppDisplayMode) {}

  fun downloadFile(contents: Map<String, Any?>) {}

  fun requestTeardown() {}

  fun onTeardown(handler: () -> Unit) {}
}

/** Account sign-in (`Aether.auth`); `rememberAuth()` also reads the account. */
object AetherAuth {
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

/** Push notifications (`Aether.notifications`). */
object AetherNotifications {
  fun requestPermission(
    onSuccess: (() -> Unit)? = null,
    onError: ((ActionError) -> Unit)? = null,
  ) {}

  fun register(onSuccess: (() -> Unit)? = null, onError: ((ActionError) -> Unit)? = null) {}

  fun unregister(onSuccess: (() -> Unit)? = null, onError: ((ActionError) -> Unit)? = null) {}
}

/** Platform dialogs (`Aether.dialog`). */
object AetherDialog {
  fun alert(message: String, title: String = "") {}

  fun confirm(
    message: String,
    title: String = "",
    onConfirm: (() -> Unit)? = null,
    onCancel: (() -> Unit)? = null,
  ) {}

  /** Opens the in-tree dialog whose `id` is `nodeId`. */
  fun show(nodeId: String) {}
}

/** Host services with no stock Compose equivalent. */
object Aether {
  val mcpApp: AetherMcpApp = AetherMcpApp
  val auth: AetherAuth = AetherAuth
  val notifications: AetherNotifications = AetherNotifications
  val camera: Camera = Camera
  val clipboard: Clipboard = Clipboard
  val dialog: AetherDialog = AetherDialog

  /** Platform facts readable outside composition; inside it, prefer `LocalAetherSys.current`. */
  val sys: AetherSys = AetherSys()

  /** Navigates to another screen of the app (same as top-level [navigate]). */
  fun navigate(route: String, replace: Boolean = false) {}

  /** Switches the app's locale (`""` returns to the device locale). */
  fun setLocale(locale: String = "") {}

  /** Calls a host function the embedding app registered under `id`. */
  fun host(id: String, vararg args: Pair<String, Any?>) {}
}
