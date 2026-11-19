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

// The Aether-only composables: streaming and error boundaries, lazily hydrated subtrees, forms,
// destructive buttons, embedded MCP Apps, media players (`Video` / `Audio`), and immediate-mode
// animated `Canvas`. Every other composable is stock Compose (`Column`, `Text`, `Button`,
// `LazyColumn`, `Canvas`, `AndroidView { WebView }`, Media3 `PlayerSurface` / `PlayerView`, ...).

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.drawscope.DrawScope

// =========================================================================
// BOUNDARIES & LAZY SUBTREES
// =========================================================================

/**
 * Streams `content` after the rest of the page: `fallback` renders until the data `content` reads
 * arrives (server streaming on the web, a placeholder on native).
 */
@Composable
fun Suspense(
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
  content: @Composable () -> Unit,
) {
  content()
}

/** Renders `fallback` instead of `content` when `content` fails to load or render. */
@Composable
fun ErrorBoundary(
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
  content: @Composable () -> Unit,
) {
  content()
}

/**
 * The fallback of the enclosing [Suspense] or [ErrorBoundary], written as its first child instead
 * of the `fallback` parameter.
 */
@Composable fun Fallback(content: @Composable () -> Unit) {}

/**
 * A subtree fetched from `src` (a route or `.pb` URL) when it scrolls into view; `content` is the
 * placeholder until then.
 */
@Composable
fun LazyView(src: String, modifier: Modifier = Modifier, content: @Composable () -> Unit = {}) {
  content()
}

// =========================================================================
// DIALOG
// =========================================================================

/**
 * An in-page dialog shown while `open` is true (`<dialog>` on the web): `modal` blocks the page
 * behind it, `ariaModal` tells assistive technology so, and `onDismissRequest` runs on Escape or a
 * backdrop tap.
 */
@Composable
fun Dialog(
  open: Boolean,
  modifier: Modifier = Modifier,
  modal: Boolean = true,
  ariaModal: Boolean = false,
  onDismissRequest: (() -> Unit)? = null,
  content: @Composable () -> Unit,
) {}

// =========================================================================
// DESTRUCTIVE BUTTON
// =========================================================================

/**
 * A Material 3 `Button` in the error colors, for an irreversible action ("Delete", "Remove").
 * Compiles to Aether's `destructive` button; takes the same parameters as `Button`.
 */
@Composable
fun DestructiveButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
  content: @Composable RowScope.() -> Unit,
) {
  Button(
    onClick = onClick,
    modifier = modifier,
    enabled = enabled,
    colors =
      ButtonDefaults.buttonColors(
        containerColor = MaterialTheme.colorScheme.error,
        contentColor = MaterialTheme.colorScheme.onError,
      ),
    contentPadding = contentPadding,
    content = content,
  )
}

// =========================================================================
// FORMS
// =========================================================================

/**
 * A form whose controls (`OutlinedTextField`, `Checkbox`, `Switch`, `Slider`, ...) submit together
 * to `onSubmit`, or to `action` with `method` / `encType` when `onSubmit` is absent. `id` names it
 * for `rememberTool(form = ...)`.
 */
@Composable
fun Form(
  id: String? = null,
  modifier: Modifier = Modifier,
  onSubmit: (() -> Unit)? = null,
  action: String = "",
  method: String = "",
  encType: String = "",
  noValidate: Boolean = false,
  content: @Composable () -> Unit,
) {
  content()
}

/**
 * A stock Material 3 `Checkbox` with an inline `label` (`NODE_TYPE_CHECKBOX` with `label`, rendered
 * as a labeled checkbox row on Android and web and a checkbox-styled `Toggle` on iOS). Without
 * `label`, `Checkbox(checked, onCheckedChange)` resolves to Material 3's `Checkbox`.
 */
@Composable
fun Checkbox(
  checked: Boolean,
  onCheckedChange: ((Boolean) -> Unit)?,
  label: String,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
) {}

/**
 * An inline date input (`<input type="date">` on the web, a compact native date picker on Android
 * and iOS) whose `value` is an ISO `"YYYY-MM-DD"` string. Stock Material 3 `DatePicker(state =
 * rememberDatePickerState())` has a distinct signature.
 */
@Composable
fun DatePicker(
  value: String,
  onValueChange: (String) -> Unit,
  modifier: Modifier = Modifier,
  placeholder: String = "",
  min: String = "",
  max: String = "",
  enabled: Boolean = true,
) {}

// =========================================================================
// EMBEDDED MCP APPS
// =========================================================================

/** Embeds the MCP App at `uri` (`ui://...`), served by `server` or bundled with this app. */
@Composable
fun McpApp(
  uri: String,
  modifier: Modifier = Modifier,
  id: String? = null,
  server: String? = null,
  format: McpAppFormat = McpAppFormat.Auto,
  displayMode: McpAppDisplayMode = McpAppDisplayMode.Inline,
  input: Map<String, Any?> = emptyMap(),
  result: Map<String, Any?>? = null,
  onToolCall: ((Map<String, Any?>) -> Unit)? = null,
  onMessage: ((Map<String, Any?>) -> Unit)? = null,
  onContextUpdate: ((Map<String, Any?>) -> Unit)? = null,
  onOpenLink: ((Map<String, Any?>) -> Unit)? = null,
  onLoad: (() -> Unit)? = null,
  onError: ((ActionError) -> Unit)? = null,
  content: @Composable () -> Unit = {},
) {
  content()
}

// =========================================================================
// WEB CONTENT
// =========================================================================

/** Sandboxed inline HTML (`<iframe srcdoc>` on the web, a WebView on native). */
@Deprecated(
  "Prefer stock Compose AndroidView(factory = { WebView(it).apply { loadDataWithBaseURL(...) } })"
)
@Composable
fun Html(
  html: String = "",
  modifier: Modifier = Modifier,
  src: String = "",
  sandbox: String = "",
  title: String = "",
) {}

/** A sandboxed web page (`<iframe src>` on the web, a WebView on native). */
@Deprecated("Prefer stock Compose AndroidView(factory = { WebView(it).apply { loadUrl(...) } })")
@Composable
fun Iframe(src: String, modifier: Modifier = Modifier, sandbox: String = "", title: String = "") {}

// =========================================================================
// MEDIA
// =========================================================================

/** A video player (`<video>` on the web, ExoPlayer on Android, AVPlayer on iOS). */
@Composable
fun Video(
  src: String,
  modifier: Modifier = Modifier,
  id: String? = null,
  poster: String = "",
  autoPlay: Boolean = false,
  controls: Boolean = true,
  muted: Boolean = false,
  loop: Boolean = false,
  playsInline: Boolean = false,
  playbackRate: Float = 1.0f,
  mediaSession: MediaSession? = null,
  background: MediaBackground = MediaBackground.None,
  pip: Pip = Pip.None,
  remotePlayback: Boolean = false,
  onPlay: ((MediaEvent) -> Unit)? = null,
  onPause: ((MediaEvent) -> Unit)? = null,
  onEnded: ((MediaEvent) -> Unit)? = null,
  onTimeUpdate: ((MediaEvent) -> Unit)? = null,
  onLoadedMetadata: ((MediaEvent) -> Unit)? = null,
  onFullscreenChange: ((MediaEvent) -> Unit)? = null,
  onPipChange: ((MediaEvent) -> Unit)? = null,
) {}

/** An audio player (`<audio>` on the web, ExoPlayer on Android, AVPlayer on iOS). */
@Composable
fun Audio(
  src: String,
  modifier: Modifier = Modifier,
  id: String? = null,
  controls: Boolean = true,
  autoPlay: Boolean = false,
  muted: Boolean = false,
  loop: Boolean = false,
  preload: String? = null,
  mediaSession: MediaSession? = null,
  background: MediaBackground = MediaBackground.None,
  remotePlayback: Boolean = false,
  onPlay: ((MediaEvent) -> Unit)? = null,
  onPause: ((MediaEvent) -> Unit)? = null,
  onEnded: ((MediaEvent) -> Unit)? = null,
  onTimeUpdate: ((MediaEvent) -> Unit)? = null,
) {}

// =========================================================================
// DECLARATIVE SVG
// =========================================================================

/**
 * The elements of an [Svg]. Attribute values are SVG attribute strings or numbers; colors may also
 * be `androidx.compose.ui.graphics.Color` or `AetherTheme.colors.*`. The members are signatures
 * only (the compiler reads them from source), so they are not `@Composable`.
 */
interface SvgScope {
  fun Path(d: String, fill: Any? = null, stroke: Any? = null, strokeWidth: Any? = null)

  fun Circle(
    cx: Any,
    cy: Any,
    r: Any,
    fill: Any? = null,
    stroke: Any? = null,
    strokeWidth: Any? = null,
  )

  fun Ellipse(cx: Any, cy: Any, rx: Any, ry: Any, fill: Any? = null, stroke: Any? = null)

  fun Rect(
    x: Any = 0,
    y: Any = 0,
    width: Any,
    height: Any,
    rx: Any? = null,
    fill: Any? = null,
    stroke: Any? = null,
  )

  fun Line(x1: Any, y1: Any, x2: Any, y2: Any, stroke: Any? = null, strokeWidth: Any? = null)

  fun Polygon(points: String, fill: Any? = null, stroke: Any? = null)

  fun Polyline(points: String, fill: Any? = null, stroke: Any? = null)

  fun Text(
    text: String,
    x: Any = 0,
    y: Any = 0,
    fill: Any? = null,
    fontSize: Any? = null,
    textAnchor: String? = null,
  )

  fun Group(transform: String? = null, content: @Composable SvgScope.() -> Unit)

  fun Defs(content: @Composable SvgScope.() -> Unit)

  fun LinearGradient(
    id: String,
    x1: Any = "0%",
    y1: Any = "0%",
    x2: Any = "100%",
    y2: Any = "0%",
    content: @Composable SvgScope.() -> Unit,
  )

  fun RadialGradient(
    id: String,
    cx: Any = "50%",
    cy: Any = "50%",
    r: Any = "50%",
    content: @Composable SvgScope.() -> Unit,
  )

  fun Stop(offset: Any, stopColor: Any, stopOpacity: Any? = null)

  fun Animate(
    attributeName: String,
    values: String = "",
    from: Any? = null,
    to: Any? = null,
    dur: String = "1s",
    repeatCount: String = "indefinite",
  )

  fun AnimateTransform(
    type: String,
    values: String = "",
    from: Any? = null,
    to: Any? = null,
    dur: String = "1s",
    repeatCount: String = "indefinite",
  )
}

/** Declarative vector graphics (`<svg>` on the web, native vector drawing on Android and iOS). */
@Deprecated("Prefer stock androidx.compose.foundation.Canvas { ... }")
@Composable
fun Svg(
  viewBox: String? = null,
  modifier: Modifier = Modifier,
  width: Any? = null,
  height: Any? = null,
  preserveAspectRatio: String? = null,
  content: @Composable SvgScope.() -> Unit,
) {}

// =========================================================================
// ANIMATED CANVAS
// =========================================================================

/**
 * What an animated [Canvas] frame can read besides the stock `DrawScope`: the time, the pointer,
 * per-canvas scratch values that survive from frame to frame, and the 2D context for text.
 */
interface AnimatedDrawScope : DrawScope {
  /** Seconds since the canvas started animating. */
  val t: Float

  /** This frame's timing. */
  val frame: CanvasFrame

  /** The pointer over the canvas, in canvas pixels. */
  val pointer: CanvasPointer

  /** Values the drawing keeps across frames (all `0f` on the first frame). */
  val scratch: FloatArray

  /** The canvas 2D context, for text (`font`, `textAlign`, `fillText`). */
  val ctx: Canvas2DContext
}

/** An animated canvas frame's timing. */
interface CanvasFrame {
  /** Seconds since the previous frame. */
  val dt: Float
}

/** The pointer over an animated canvas. */
interface CanvasPointer {
  val x: Float
  val y: Float
  val isDown: Boolean
}

/** The text calls of the canvas 2D context. */
interface Canvas2DContext {
  var font: String
  var textAlign: String

  fun fillText(text: String, x: Float, y: Float)
}

/**
 * A stock `Canvas` that Aether redraws every frame, up to `targetFps`, while `animate` is true;
 * [AnimatedDrawScope] adds the time, pointer and scratch values to the `DrawScope`. Without
 * `animate`, `Canvas(modifier) { ... }` is stock Compose.
 */
@Composable
fun Canvas(
  modifier: Modifier,
  animate: Boolean,
  targetFps: Int = 60,
  onDraw: AnimatedDrawScope.() -> Unit,
) {}
