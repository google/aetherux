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

/**
 * The Aether-only Compose APIs (package `com.google.aetherux`), declared against real AndroidX
 * Compose.
 *
 * A screen's UI is stock Jetpack Compose, imported from `androidx.compose.*`. This package adds
 * only what Compose itself has no word for: screen metadata (`@Screen`, `@McpApp`), persistent and
 * remote state (`rememberSessionState`, `rememberQuery`, `rememberEntity`), agent tools
 * (`rememberTool`), host actions (`navigate`, `Aether.*`), design tokens (`AetherTheme`), the
 * Aether-only composables (`Suspense`, `LazyView`, `McpApp`, ...), and the `Modifier` extensions
 * for web and accessibility semantics Compose does not model.
 *
 * Nothing runs these declarations: `aether_compose_compiler` reads the screen source and lowers it
 * to a `UIScreen`. They exist so a screen type-checks in an editor against the same AndroidX
 * Compose an Android app uses, and as the signature reference for the compiler. Bodies are
 * therefore minimal (a composable calls its `content`, a hook returns a remembered default, an
 * action does nothing).
 *
 * Nothing here redeclares a stock Compose API: a name that exists in `androidx.compose.*` is used
 * from there.
 */
@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

// =========================================================================
// SCREEN & COMPONENT ANNOTATIONS
// =========================================================================

/**
 * Marks a top-level `@Composable fun` (or a `class` with a `@Composable fun Content()`) as a
 * routable screen and carries its page metadata.
 */
@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS)
@Retention(AnnotationRetention.SOURCE)
annotation class Screen(
  val id: String = "",
  val title: String = "",
  val description: String = "",
  val lang: String = "",
  val dir: String = "",
  val offline: String = "",
  val trusted: Boolean = true,
  /**
   * Background revalidation of the cached screen: `0` never (default), `-1` on every visit, or N
   * seconds.
   */
  val revalidateSeconds: Int = 0,
  /** Server push channels this screen subscribes to while it is visible. */
  val channels: Array<String> = [],
)

/** Marks a composable whose call sites may be served by a server-rendered remote subtree. */
@Target(AnnotationTarget.FUNCTION) @Retention(AnnotationRetention.SOURCE) annotation class Remotable

/** Binds a composable to a registered native view package component. */
@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS)
@Retention(AnnotationRetention.SOURCE)
annotation class AetherNativeView(val component: String = "")

// =========================================================================
// MCP APPS
// =========================================================================

/** Content-security domains an MCP App needs (`UIScreen.mcp_app_meta.csp`). */
@Retention(AnnotationRetention.SOURCE)
annotation class McpAppCsp(
  val connectDomains: Array<String> = [],
  val resourceDomains: Array<String> = [],
  val frameDomains: Array<String> = [],
  val baseUriDomains: Array<String> = [],
)

/** One MCP App entry point (`UIScreen.mcp_app_meta.entrypoints`). */
@Retention(AnnotationRetention.SOURCE)
annotation class McpAppEntrypoint(
  val type: String = "inline",
  val title: String = "",
  val icon: String = "",
  val name: String = "",
  val description: String = "",
  val visibility: Array<String> = ["model", "app"],
)

/**
 * Publishes a screen as an MCP App (`UIScreen.mcp_app_meta`, plus the `.mcp.json` / `.mcp.html`
 * sidecars). The `McpApp(...)` composable embeds one.
 */
@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS)
@Retention(AnnotationRetention.SOURCE)
annotation class McpApp(
  val uri: String = "",
  val prefersBorder: Boolean = false,
  val domain: String = "",
  val visibility: Array<String> = [],
  val permissions: Array<String> = [],
  val csp: McpAppCsp = McpAppCsp(),
  val entrypoints: Array<McpAppEntrypoint> = [],
)

/** The same metadata as [McpApp], for a screen that also embeds `McpApp(...)` composables. */
@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS)
@Retention(AnnotationRetention.SOURCE)
annotation class McpAppMeta(
  val uri: String = "",
  val prefersBorder: Boolean = false,
  val domain: String = "",
  val visibility: Array<String> = [],
  val permissions: Array<String> = [],
  val csp: McpAppCsp = McpAppCsp(),
  val entrypoints: Array<McpAppEntrypoint> = [],
)

/** How an embedded `McpApp(...)` is rendered. */
enum class McpAppFormat(val value: String) {
  Auto("auto"),
  Aether("aether"),
  Html("html"),
}

/** Where an embedded `McpApp(...)` is displayed. */
enum class McpAppDisplayMode(val value: String) {
  Inline("inline"),
  Fullscreen("fullscreen"),
  Pip("pip"),
}

// =========================================================================
// AGENT TOOLS
// =========================================================================

/** Who may call an agent tool declared with `rememberTool`. */
enum class ToolScope(val value: String) {
  Foreground("foreground"),
  Background("background"),
  Model("model"),
  App("app"),
}

/**
 * One parameter of an agent tool. `bind` names the state variable the argument is written to before
 * the tool body runs.
 */
data class ToolParam(
  val type: String = "string",
  val description: String = "",
  val required: Boolean = false,
  val bind: Any? = null,
  val enumValues: List<String> = emptyList(),
  val pattern: String = "",
  val properties: Map<String, Any?> = emptyMap(),
)

// =========================================================================
// SHARED ENUMS & EVENT PAYLOADS
// =========================================================================

/** The Aether design-system variant of a control (`UINode.variant`). */
enum class ComponentVariant {
  Unspecified,
  Primary,
  Secondary,
  Outline,
  Ghost,
  Destructive,
}

/** The Aether design-system size of a control (`UINode.size`). */
enum class ComponentSize {
  Unspecified,
  ExtraSmall,
  Small,
  Medium,
  Large,
  ExtraLarge,
}

/** The line style of a one-sided border (`Modifier.borderTop(...)`, ...). */
enum class BorderStyle(val value: String) {
  Solid("solid"),
  Dashed("dashed"),
  Dotted("dotted"),
  None("none"),
}

/** Which variant of an icon's glyph is drawn (`UINode.icon_fill`). */
enum class IconFill {
  /** The platform's default glyph. */
  Unspecified,
  Outline,
  Filled,
}

/** Whether a `Video` / `Audio` keeps playing in the background (`media.background`). */
enum class MediaBackground {
  None,
  Audio,
}

/** When a `Video` enters picture-in-picture (`media.pip`). */
enum class Pip {
  None,
  Manual,
  Auto,
}

/** The lock-screen / notification metadata of a `Video` or `Audio` (`media.session`). */
data class MediaSession(
  val title: String = "",
  /** The artist, or the channel name for a video. */
  val artist: String = "",
  val album: String = "",
  /** An http(s) image URL. */
  val artwork: String = "",
  /** Seconds; 0 uses the player's own duration. */
  val duration: Double = 0.0,
)

/**
 * The `$event` a pointer drag end / swipe handler receives (`onSwipe*`). Each property lowers to
 * the same-named `$event` field the runtimes populate: positions in dp relative to the node,
 * `dx`/`dy` the total travel, `velocityX`/`velocityY` the release velocity in dp/s, and `direction`
 * one of `"left"`, `"right"`, `"up"`, `"down"` (`""` when the drag was not a swipe).
 */
data class SwipeEvent(
  val direction: String = "",
  val x: Double = 0.0,
  val y: Double = 0.0,
  val startX: Double = 0.0,
  val startY: Double = 0.0,
  val endX: Double = 0.0,
  val endY: Double = 0.0,
  val dx: Double = 0.0,
  val dy: Double = 0.0,
  val velocityX: Double = 0.0,
  val velocityY: Double = 0.0,
)

/** The `$event` a `Video` / `Audio` media handler receives (`onTimeUpdate`, `onEnded`, ...). */
data class MediaEvent(
  val currentTime: Double = 0.0,
  val duration: Double = 0.0,
  val buffered: Double = 0.0,
  val playbackRate: Double = 1.0,
  val muted: Boolean = false,
  val playing: Boolean = false,
  val fullscreen: Boolean = false,
  val pip: Boolean = false,
  val remote: Boolean = false,
  val deviceName: String = "",
)

/** The `$event` an `onNotification` handler receives when the user opens a notification. */
data class NotificationEvent(
  val id: String = "",
  val route: String = "",
  val params: Map<String, String> = emptyMap(),
  val title: String = "",
  val body: String = "",
)

/** The error an action's `onError` handler receives. */
data class ActionError(val message: String = "")

/** The error an `Aether.auth` action's `onError` handler receives. */
data class AuthError(val error: String = "", val message: String = "")
