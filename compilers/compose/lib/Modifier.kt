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

// Aether-only `Modifier` extensions, on the real `androidx.compose.ui.Modifier`: stylesheet
// classes and ids, web layout and border concepts Compose has no modifier for, heading levels and
// other accessibility semantics, viewport and swipe events, drag and drop, and analytics.
//
// A concept stock Compose expresses is written the stock way and is not repeated here: `padding`,
// `size`, `background`, `border`, `clip`, `clickable`, `combinedClickable`, `semantics`,
// `testTag`, `alpha`, `shadow`, `zIndex`, `weight`, `align`, `verticalScroll`, `focusRequester`,
// and the `Text(color = ..., fontSize = ..., lineHeight = ...)` parameters.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// =========================================================================
// STYLESHEET CLASSES & IDENTITY
// =========================================================================

/**
 * Applies the app stylesheet class `name` (a `.name { ... }` rule in the app's stylesheets). The
 * build also generates a typed `Modifier.<camelName>()` per class in `com.google.aetherux.styles`.
 */
fun Modifier.className(name: String): Modifier = this

/** The node id actions and `rememberTool(form = ...)` refer to, and the web `id` attribute. */
fun Modifier.id(id: String): Modifier = this

/** A tooltip / the web `title` attribute. */
fun Modifier.title(text: String): Modifier = this

/** The language of this subtree's text (BCP 47, e.g. `"ja"`). */
fun Modifier.lang(tag: String): Modifier = this

/** The locale of this subtree's formatting (BCP 47, e.g. `"ja-JP"`). */
fun Modifier.locale(tag: String): Modifier = this

/** The text direction of this subtree: `"ltr"`, `"rtl"` or `"auto"`. */
fun Modifier.dir(dir: String): Modifier = this

/** Mirrors this node's drawing (an icon, an arrow) in a right-to-left layout. */
fun Modifier.autoMirror(mirror: Boolean = true): Modifier = this

// =========================================================================
// LAYOUT
// =========================================================================

/** A CSS width (`"auto"`, `"50%"`, `"min-content"`, ...); use `Modifier.width(Dp)` for dp. */
fun Modifier.width(css: String): Modifier = this

/** A CSS height (`"auto"`, `"50%"`, `"100vh"`, ...); use `Modifier.height(Dp)` for dp. */
fun Modifier.height(css: String): Modifier = this

/** A minimum width (`min-width`); `Modifier.widthIn(min = ...)` is the Compose form. */
fun Modifier.minWidth(value: Dp): Modifier = this

/** A CSS minimum width (`"50%"`, `"min-content"`, ...). */
fun Modifier.minWidth(css: String): Modifier = this

/** A maximum width (`max-width`); `Modifier.widthIn(max = ...)` is the Compose form. */
fun Modifier.maxWidth(value: Dp): Modifier = this

fun Modifier.maxWidth(css: String): Modifier = this

/** A minimum height (`min-height`); `Modifier.heightIn(min = ...)` is the Compose form. */
fun Modifier.minHeight(value: Dp): Modifier = this

/** A CSS minimum height (`"100vh"`, ...). */
fun Modifier.minHeight(css: String): Modifier = this

fun Modifier.maxHeight(value: Dp): Modifier = this

fun Modifier.maxHeight(css: String): Modifier = this

/** Outer spacing on every side. Compose has none: prefer `Arrangement.spacedBy` or `padding`. */
fun Modifier.margin(all: Dp): Modifier = this

fun Modifier.margin(horizontal: Dp = 0.dp, vertical: Dp = 0.dp): Modifier = this

fun Modifier.margin(start: Dp = 0.dp, top: Dp = 0.dp, end: Dp = 0.dp, bottom: Dp = 0.dp): Modifier =
  this

/** A CSS margin (`"auto"`, `"0 auto"`, ...). */
fun Modifier.margin(css: String): Modifier = this

fun Modifier.marginTop(value: Dp): Modifier = this

fun Modifier.marginBottom(value: Dp): Modifier = this

fun Modifier.marginStart(value: Dp): Modifier = this

fun Modifier.marginEnd(value: Dp): Modifier = this

/** How much this child grows into free space (`flex-grow`); `Modifier.weight` in a Row/Column. */
fun Modifier.flexGrow(grow: Float): Modifier = this

/** How much this child shrinks when space runs out (`flex-shrink`, default 1). */
fun Modifier.flexShrink(shrink: Float): Modifier = this

fun Modifier.flexBasis(basis: Dp): Modifier = this

/** `"wrap"` lets a Row or Column wrap its children (prefer stock `FlowRow` / `FlowColumn`). */
fun Modifier.flexWrap(wrap: String): Modifier = this

/** Overrides the parent's cross-axis alignment for this child (`"flex-start"`, `"center"`, ...). */
fun Modifier.alignSelf(value: String): Modifier = this

/** A CSS `display` value (`"flex"`, `"none"`, ...). */
fun Modifier.display(value: String): Modifier = this

/** `"relative"`, `"absolute"`, `"fixed"` or `"sticky"`, with [top] / [start] / ... offsets. */
fun Modifier.position(value: String): Modifier = this

fun Modifier.top(value: Dp): Modifier = this

fun Modifier.bottom(value: Dp): Modifier = this

fun Modifier.start(value: Dp): Modifier = this

fun Modifier.end(value: Dp): Modifier = this

/** A physical left offset, kept on the left in a right-to-left layout (use [start] to mirror). */
fun Modifier.left(value: Dp): Modifier = this

/** A physical right offset, kept on the right in a right-to-left layout (use [end] to mirror). */
fun Modifier.right(value: Dp): Modifier = this

// =========================================================================
// BORDERS, SHADOWS & MATERIALS
// =========================================================================

/** A border on the top edge only. */
fun Modifier.borderTop(width: Dp, color: Color, style: BorderStyle = BorderStyle.Solid): Modifier =
  this

/** A border on the bottom edge only. */
fun Modifier.borderBottom(
  width: Dp,
  color: Color,
  style: BorderStyle = BorderStyle.Solid,
): Modifier = this

/** A border on the leading edge only (left in LTR, right in RTL). */
fun Modifier.borderStart(
  width: Dp,
  color: Color,
  style: BorderStyle = BorderStyle.Solid,
): Modifier = this

/** A border on the trailing edge only. */
fun Modifier.borderEnd(width: Dp, color: Color, style: BorderStyle = BorderStyle.Solid): Modifier =
  this

/** A dashed border (`Modifier.border` draws solid lines). */
fun Modifier.borderDashed(width: Dp, color: Color, shape: Shape = RectangleShape): Modifier = this

/** A CSS `box-shadow` (offsets, blur, spread, color); `Modifier.shadow` is an elevation. */
fun Modifier.boxShadow(css: String): Modifier = this

/** Blurs what is drawn behind this node (`backdrop-filter`, iOS materials). */
fun Modifier.backdropBlur(radius: Dp): Modifier = this

/** A platform material (`"thin"`, `"regular"`, `"thick"`, `"chrome"`). */
fun Modifier.surfaceMaterial(material: String): Modifier = this

/** A CSS `transform` (`"rotate(12deg) scale(1.1)"`); prefer `rotate`, `scale`, `graphicsLayer`. */
fun Modifier.transform(css: String): Modifier = this

/** A repeating effect: `"shimmer"`, `"pulse"`, `"spin"`, ... */
fun Modifier.infiniteAnimation(spec: String): Modifier = this

/** Draws this node as a loading skeleton. */
fun Modifier.skeleton(enabled: Boolean = true): Modifier = this

// =========================================================================
// TEXT & POINTER
// =========================================================================

/** CSS `white-space` (`"pre-line"`, `"nowrap"`, ...). */
fun Modifier.whiteSpace(value: String): Modifier = this

/**
 * A CSS line height: a design token (`"var(--leading-tight)"`), a percentage or a unitless
 * multiplier. Use `Text(lineHeight = 20.sp)` for a fixed value.
 */
fun Modifier.lineHeight(css: String): Modifier = this

/** CSS `word-break` (`"break-all"`, `"keep-all"`, ...). */
fun Modifier.wordBreak(value: String): Modifier = this

/** CSS `text-transform` (`"uppercase"`, `"capitalize"`, ...). */
fun Modifier.textTransform(value: String): Modifier = this

/** Whether the user can select this text. */
fun Modifier.userSelectable(selectable: Boolean = true): Modifier = this

/** The mouse cursor over this node (`"pointer"`, `"text"`, `"grab"`, ...). */
fun Modifier.cursor(cursor: String): Modifier = this

// =========================================================================
// FORMS & IMAGES
// =========================================================================

/**
 * Names this control `name` in its `Form` (submitted values, `rememberTool(form = ...)`) and sets
 * client-side validation rules (`required`, `minLength`, `maxLength`, `pattern`).
 */
fun Modifier.formField(
  name: String = "",
  required: Boolean = false,
  minLength: Int? = null,
  maxLength: Int? = null,
  pattern: String? = null,
): Modifier = this

/** Marks a stock `Button` inside a [Form] as the form's submit button (`type="submit"`). */
fun Modifier.formSubmit(): Modifier = this

/** Lets the user pinch or double-tap to zoom this image. */
fun Modifier.zoomable(enabled: Boolean = true): Modifier = this

/** When this image loads: `"lazy"` (as it nears the viewport) or `"eager"`. */
fun Modifier.loading(mode: String): Modifier = this

/** Groups this image with others sharing `id` into one swipeable full-screen gallery. */
fun Modifier.gallery(id: String): Modifier = this

// =========================================================================
// SEMANTICS & ACCESSIBILITY
// =========================================================================

/**
 * Makes this node a heading of `level` 1-6. `Modifier.semantics { heading() }` is a level-2
 * heading, and a `Text` styled with a Material heading role takes that role's level.
 */
fun Modifier.a11yHeadingLevel(level: Int): Modifier = this

/** Marks a `Text` as a paragraph (`<p>`). */
fun Modifier.paragraph(): Modifier = this

/** The HTML element this node renders as on the web (`"nav"`, `"article"`, `"aside"`, ...). */
fun Modifier.semanticTag(tag: String): Modifier = this

/** The accessible name (prefer `semantics { contentDescription = ... }`). */
fun Modifier.a11yLabel(label: String): Modifier = this

/** An accessibility hint read after the label. */
fun Modifier.a11yHint(hint: String): Modifier = this

/** An ARIA role with no Compose `Role` (`"navigation"`, `"search"`, `"status"`, ...). */
fun Modifier.a11yRole(role: String): Modifier = this

/** Announces changes: `"polite"` or `"assertive"` (prefer `semantics { liveRegion = ... }`). */
fun Modifier.a11yLive(mode: String): Modifier = this

/** Hides this subtree from assistive technologies. */
fun Modifier.a11yHidden(hidden: Boolean = true): Modifier = this

/** Whether this disclosure control is expanded. */
fun Modifier.a11yExpanded(expanded: Boolean = true): Modifier = this

/** Hides this subtree visually and from assistive technologies (`hidden`). */
fun Modifier.hidden(hidden: Boolean = true): Modifier = this

/** Makes this subtree non-interactive and unfocusable (`inert`). */
fun Modifier.inert(inert: Boolean = true): Modifier = this

/** The keyboard focus order (`tabindex`). */
fun Modifier.tabIndex(index: Int): Modifier = this

// =========================================================================
// EVENTS
// =========================================================================

/**
 * Runs `action` when at least `ratio` of this node is visible, after `dwellMs`; `once` runs it on
 * the first time only.
 */
fun Modifier.onVisible(
  ratio: Float = 0f,
  exitRatio: Float = -1f,
  dwellMs: Int = 0,
  once: Boolean = false,
  action: () -> Unit,
): Modifier = this

/** Runs `action` when this node leaves the viewport. */
fun Modifier.onHidden(
  ratio: Float = 0f,
  exitRatio: Float = -1f,
  dwellMs: Int = 0,
  once: Boolean = false,
  action: () -> Unit,
): Modifier = this

/** Runs `action` when this node becomes the most visible member of `group` (scroll spy). */
fun Modifier.onActive(
  group: String = "",
  ratio: Float = 0f,
  exitRatio: Float = -1f,
  action: () -> Unit,
): Modifier = this

/** Runs `action` when this node stops being the most visible member of `group`. */
fun Modifier.onInactive(
  group: String = "",
  ratio: Float = 0f,
  exitRatio: Float = -1f,
  action: () -> Unit,
): Modifier = this

/** Runs `action` when a lazy list scrolls near its end (infinite scroll). */
fun Modifier.onEndReached(action: () -> Unit): Modifier = this

fun Modifier.onSwipe(action: (SwipeEvent) -> Unit): Modifier = this

fun Modifier.onSwipeLeft(action: (SwipeEvent) -> Unit): Modifier = this

fun Modifier.onSwipeRight(action: (SwipeEvent) -> Unit): Modifier = this

fun Modifier.onSwipeUp(action: (SwipeEvent) -> Unit): Modifier = this

fun Modifier.onSwipeDown(action: (SwipeEvent) -> Unit): Modifier = this

fun Modifier.onHoverStart(action: () -> Unit): Modifier = this

fun Modifier.onHoverEnd(action: () -> Unit): Modifier = this

/** Runs `action` when this node gains keyboard focus. */
fun Modifier.onFocus(action: () -> Unit): Modifier = this

/** Runs `action` when this node loses keyboard focus. */
fun Modifier.onBlur(action: () -> Unit): Modifier = this

/** Runs `action` when a key is pressed while this node has focus. */
fun Modifier.onKeyDown(action: (key: String) -> Unit): Modifier = this

/** Runs `action` when the user opens a notification that targets this screen. */
fun Modifier.onNotification(action: (NotificationEvent) -> Unit): Modifier = this

// =========================================================================
// MEDIA SESSION
// =========================================================================

/**
 * Runs `action` when the lock screen / notification / headset asks a `Video` for the next track.
 */
fun Modifier.onNextTrack(action: () -> Unit): Modifier = this

/** Runs `action` when the media session asks a `Video` for the previous track. */
fun Modifier.onPreviousTrack(action: () -> Unit): Modifier = this

// =========================================================================
// DRAG & DROP
// =========================================================================

/** Makes this node a drag source. */
fun Modifier.draggable(enabled: Boolean = true): Modifier = this

fun Modifier.onDragStart(action: () -> Unit): Modifier = this

fun Modifier.onDragEnd(action: () -> Unit): Modifier = this

/** Makes this node a drop target; `action` runs while a dragged node is over it. */
fun Modifier.onDragOver(action: () -> Unit): Modifier = this

/**
 * Called in an [onDragOver] action: lets the dragged node drop here (the web refuses a drop unless
 * the `dragover` event's default action is prevented).
 */
fun preventDefault() {}

fun Modifier.onDrop(action: () -> Unit): Modifier = this

/**
 * Binds a horizontal drag on this node to the state named `stateKey`, which holds the drag's x
 * offset (in dp) while the user drags.
 */
fun Modifier.gestureDragXKey(stateKey: String): Modifier = this

/** What a bounded drag does past its limits (STATE_SEMANTICS.md §31.2). */
enum class BoundsBehavior {
  /** Rubber band on Apple platforms, clamp elsewhere. */
  Platform,
  /** The value stops at the limit. */
  Clamp,
  /** The value moves past the limit with increasing resistance and springs back on release. */
  RubberBand,
}

/**
 * Limits (dp) for the drag state this node's `detectDragGestures` / `detectTransformGestures`
 * writes. An unset limit is open.
 */
fun Modifier.dragBounds(
  minX: Float? = null,
  maxX: Float? = null,
  minY: Float? = null,
  maxY: Float? = null,
  behavior: BoundsBehavior = BoundsBehavior.Platform,
  rubberBandCoefficient: Float? = null,
): Modifier = this

/**
 * Resting positions (dp) for this node's drag state: on release the value springs to the snap
 * point nearest where the fling would carry it, and the state named [indexKey] gets its index.
 */
fun Modifier.snapPoints(
  x: List<Float> = emptyList(),
  y: List<Float> = emptyList(),
  indexKey: String = "",
): Modifier = this

/** The spring a release (snap or rubber-band return) moves on. Default: the platform's. */
fun Modifier.releaseSpring(spec: androidx.compose.animation.core.AnimationSpec<Float>): Modifier =
  this

/**
 * Rotation limits (degrees) for this node's `detectTransformGestures` / `transformable` state, and
 * what a pinch or rotation past its limits does: rubber band (the platform default) and spring back
 * when the fingers lift, or clamp.
 */
fun Modifier.transformBounds(
  minRotation: Float? = null,
  maxRotation: Float? = null,
  behavior: BoundsBehavior = BoundsBehavior.Platform,
): Modifier = this

/** What a pinch or rotation ended at (STATE_SEMANTICS.md §31.4). */
class TransformEndEvent(
  val scale: Float,
  val rotation: Float,
  val focalX: Float,
  val focalY: Float,
)

/** Runs once when the fingers lift from a pinch, never per frame. */
fun Modifier.onPinchEnd(action: (TransformEndEvent) -> Unit): Modifier = this

/** Runs once when the fingers lift from a rotation, never per frame. */
fun Modifier.onRotateEnd(action: (TransformEndEvent) -> Unit): Modifier = this

// =========================================================================
// ANALYTICS
// =========================================================================

/** Reports impressions and interactions of this node to the app's analytics sink. */
fun Modifier.tracking(
  id: String,
  type: String = "",
  description: String = "",
  payload: String = "",
): Modifier = this
