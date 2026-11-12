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

@file:Suppress("WildcardImport", "PackageName", "UNUSED_PARAMETER", "UNUSED_VARIABLE")

package com.google.aetherux.dsl

import com.google.aetherux.protocol.*

// `Modifier`: layout, style, accessibility and event modifiers.

/**
 * The `$event` a pointer drag end / swipe handler receives (`onSwipe*`). Each property lowers to
 * the same-named `$event` field the runtimes populate: positions in dp relative to the node,
 * `dx`/`dy` the total travel, `velocityX`/`velocityY` the release velocity in dp/s, and `direction`
 * one of `"left"`, `"right"`, `"up"`, `"down"` (`""` when the drag was not a swipe).
 */
class SwipeEvent(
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

/**
 * The `$event` a media handler receives (`onTimeUpdate`, `onPlay`, `onFullscreenChange`, ...). Each
 * property lowers to the same-named `$event` field the runtimes populate: times in seconds,
 * `buffered` the end of the buffered range, and `playing` / `muted` / `fullscreen` the element's
 * state when the event fired.
 */
class MediaEvent(
  val currentTime: Double = 0.0,
  val duration: Double = 0.0,
  val buffered: Double = 0.0,
  val playbackRate: Double = 1.0,
  val muted: Boolean = false,
  val playing: Boolean = false,
  val fullscreen: Boolean = false,
  /** `onPipChange`: whether the node is in picture-in-picture (STATE_SEMANTICS.md §23). */
  val pip: Boolean = false,
  /** `onRemotePlaybackChange`: whether playback is on a remote device, and its name. */
  val remote: Boolean = false,
  val deviceName: String = "",
)

/**
 * The `$event` a foreground push notification handler receives (`onNotification` when
 * `notifications.foreground` is `"action"`, `STATE_SEMANTICS.md` §25).
 */
class NotificationEvent(
  val id: String = "",
  val route: String = "",
  val params: Map<String, String> = emptyMap(),
  val title: String = "",
  val body: String = "",
)

// =========================================================================
// MODIFIERS
// =========================================================================

open class Modifier(val styles: Map<String, Any> = emptyMap()) {
  companion object : Modifier(emptyMap())

  fun withStyle(key: String, value: Any): Modifier {
    val next = mutableMapOf<String, Any>()
    next.putAll(styles)
    next[key] = value
    return Modifier(next)
  }

  fun then(other: Modifier): Modifier {
    val next = mutableMapOf<String, Any>()
    next.putAll(this.styles)
    next.putAll(other.styles)
    return Modifier(next)
  }

  fun padding(dp: DpValue): Modifier = withStyle("padding", dp.toString())

  fun padding(paddingStr: String): Modifier = withStyle("padding", paddingStr)

  fun padding(horizontal: DpValue, vertical: DpValue): Modifier {
    var m = this
    if (horizontal.value.toInt() != 0) m = m.withStyle("paddingHorizontal", horizontal.toString())
    if (vertical.value.toInt() != 0) m = m.withStyle("paddingVertical", vertical.toString())
    return m
  }

  fun padding(
    start: DpValue = 0.dp,
    top: DpValue = 0.dp,
    end: DpValue = 0.dp,
    bottom: DpValue = 0.dp,
    left: DpValue = 0.dp,
    right: DpValue = 0.dp,
    horizontal: DpValue = 0.dp,
    vertical: DpValue = 0.dp,
  ): Modifier {
    var m = this
    if (start.value.toInt() != 0) m = m.withStyle("paddingStart", start.toString())
    if (top.value.toInt() != 0) m = m.withStyle("paddingTop", top.toString())
    if (end.value.toInt() != 0) m = m.withStyle("paddingEnd", end.toString())
    if (bottom.value.toInt() != 0) m = m.withStyle("paddingBottom", bottom.toString())
    if (left.value.toInt() != 0) m = m.withStyle("paddingLeft", left.toString())
    if (right.value.toInt() != 0) m = m.withStyle("paddingRight", right.toString())
    if (horizontal.value.toInt() != 0) m = m.withStyle("paddingHorizontal", horizontal.toString())
    if (vertical.value.toInt() != 0) m = m.withStyle("paddingVertical", vertical.toString())
    return m
  }

  fun absolutePadding(dp: DpValue): Modifier = withStyle("padding", dp.toString())

  fun absolutePadding(
    left: DpValue = 0.dp,
    top: DpValue = 0.dp,
    right: DpValue = 0.dp,
    bottom: DpValue = 0.dp,
  ): Modifier {
    var m = this
    if (left.value.toInt() != 0) m = m.withStyle("paddingLeft", left.toString())
    if (top.value.toInt() != 0) m = m.withStyle("paddingTop", top.toString())
    if (right.value.toInt() != 0) m = m.withStyle("paddingRight", right.toString())
    if (bottom.value.toInt() != 0) m = m.withStyle("paddingBottom", bottom.toString())
    return m
  }

  fun paddingStart(dp: DpValue): Modifier = withStyle("paddingStart", dp.toString())

  fun paddingEnd(dp: DpValue): Modifier = withStyle("paddingEnd", dp.toString())

  fun paddingLeft(dp: DpValue): Modifier = withStyle("paddingLeft", dp.toString())

  fun paddingRight(dp: DpValue): Modifier = withStyle("paddingRight", dp.toString())

  fun paddingTop(dp: DpValue): Modifier = withStyle("paddingTop", dp.toString())

  fun paddingBottom(dp: DpValue): Modifier = withStyle("paddingBottom", dp.toString())

  fun paddingHorizontal(dp: DpValue): Modifier = withStyle("paddingHorizontal", dp.toString())

  fun paddingVertical(dp: DpValue): Modifier = withStyle("paddingVertical", dp.toString())

  fun margin(dp: DpValue): Modifier = withStyle("margin", dp.toString())

  fun margin(marginStr: String): Modifier = withStyle("margin", marginStr)

  fun margin(horizontal: DpValue, vertical: DpValue): Modifier {
    var m = this
    if (horizontal.value.toInt() != 0) m = m.withStyle("marginHorizontal", horizontal.toString())
    if (vertical.value.toInt() != 0) m = m.withStyle("marginVertical", vertical.toString())
    return m
  }

  fun margin(
    start: DpValue = 0.dp,
    top: DpValue = 0.dp,
    end: DpValue = 0.dp,
    bottom: DpValue = 0.dp,
    left: DpValue = 0.dp,
    right: DpValue = 0.dp,
    horizontal: DpValue = 0.dp,
    vertical: DpValue = 0.dp,
  ): Modifier {
    var m = this
    if (start.value.toInt() != 0) m = m.withStyle("marginStart", start.toString())
    if (top.value.toInt() != 0) m = m.withStyle("marginTop", top.toString())
    if (end.value.toInt() != 0) m = m.withStyle("marginEnd", end.toString())
    if (bottom.value.toInt() != 0) m = m.withStyle("marginBottom", bottom.toString())
    if (left.value.toInt() != 0) m = m.withStyle("marginLeft", left.toString())
    if (right.value.toInt() != 0) m = m.withStyle("marginRight", right.toString())
    if (horizontal.value.toInt() != 0) m = m.withStyle("marginHorizontal", horizontal.toString())
    if (vertical.value.toInt() != 0) m = m.withStyle("marginVertical", vertical.toString())
    return m
  }

  fun marginStart(dp: DpValue): Modifier = withStyle("marginStart", dp.toString())

  fun marginEnd(dp: DpValue): Modifier = withStyle("marginEnd", dp.toString())

  fun marginLeft(dp: DpValue): Modifier = withStyle("marginLeft", dp.toString())

  fun marginRight(dp: DpValue): Modifier = withStyle("marginRight", dp.toString())

  fun marginTop(dp: DpValue): Modifier = withStyle("marginTop", dp.toString())

  fun marginBottom(dp: DpValue): Modifier = withStyle("marginBottom", dp.toString())

  fun marginHorizontal(dp: DpValue): Modifier = withStyle("marginHorizontal", dp.toString())

  fun marginVertical(dp: DpValue): Modifier = withStyle("marginVertical", dp.toString())

  /** A margin edge as CSS text, e.g. `marginLeft("auto")` to push an item to the end of a row. */
  fun marginLeft(value: String): Modifier = withStyle("marginLeft", value)

  fun marginRight(value: String): Modifier = withStyle("marginRight", value)

  fun marginTop(value: String): Modifier = withStyle("marginTop", value)

  fun marginBottom(value: String): Modifier = withStyle("marginBottom", value)

  fun marginStart(value: String): Modifier = withStyle("marginStart", value)

  fun marginEnd(value: String): Modifier = withStyle("marginEnd", value)

  fun borderRadius(dp: DpValue): Modifier = withStyle("borderRadius", dp.value.toInt())

  fun topStartRadius(dp: DpValue): Modifier = withStyle("topStartRadius", dp.toString())

  fun topEndRadius(dp: DpValue): Modifier = withStyle("topEndRadius", dp.toString())

  fun bottomStartRadius(dp: DpValue): Modifier = withStyle("bottomStartRadius", dp.toString())

  fun bottomEndRadius(dp: DpValue): Modifier = withStyle("bottomEndRadius", dp.toString())

  fun topLeftRadius(dp: DpValue): Modifier = withStyle("topLeftRadius", dp.toString())

  fun topRightRadius(dp: DpValue): Modifier = withStyle("topRightRadius", dp.toString())

  fun bottomLeftRadius(dp: DpValue): Modifier = withStyle("bottomLeftRadius", dp.toString())

  fun bottomRightRadius(dp: DpValue): Modifier = withStyle("bottomRightRadius", dp.toString())

  fun start(dp: DpValue): Modifier = withStyle("start", dp.toString())

  fun end(dp: DpValue): Modifier = withStyle("end", dp.toString())

  fun left(dp: DpValue): Modifier = withStyle("left", dp.toString())

  fun right(dp: DpValue): Modifier = withStyle("right", dp.toString())

  fun top(dp: DpValue): Modifier = withStyle("top", dp.toString())

  fun bottom(dp: DpValue): Modifier = withStyle("bottom", dp.toString())

  fun inset(dp: DpValue): Modifier = withStyle("inset", dp.toString())

  fun background(color: Color, shape: Shape? = null): Modifier {
    var mod = withStyle("background", Literal(color.toString()))
    if (shape is RoundedCornerShape) {
      mod = mod.borderRadius(shape.topStart)
    } else if (shape is AbsoluteRoundedCornerShape) {
      mod = mod.borderRadius(shape.topLeft)
    }
    return mod
  }

  fun background(colorExpr: AetherExpression): Modifier = withStyle("background", colorExpr)

  fun backdropBlur(dp: DpValue): Modifier = withStyle("backdropBlur", dp.toString())

  fun backdropBlur(radiusStr: String): Modifier = withStyle("backdropBlur", radiusStr)

  fun backdropBlur(radiusExpr: AetherExpression): Modifier = withStyle("backdropBlur", radiusExpr)

  fun surfaceMaterial(material: String): Modifier = withStyle("surfaceMaterial", material)

  fun surfaceMaterial(materialExpr: AetherExpression): Modifier =
    withStyle("surfaceMaterial", materialExpr)

  fun fillMaxWidth(): Modifier = withStyle("width", "100%")

  fun fillMaxHeight(): Modifier = withStyle("height", "100%")

  fun fillMaxSize(): Modifier = fillMaxWidth().fillMaxHeight()

  fun height(dp: DpValue): Modifier = withStyle("height", dp.toString())

  fun height(heightStr: String): Modifier = withStyle("height", heightStr)

  fun width(dp: DpValue): Modifier = withStyle("width", dp.toString())

  fun width(widthStr: String): Modifier = withStyle("width", widthStr)

  fun size(size: DpValue): Modifier = width(size).height(size)

  fun size(widthDp: DpValue, heightDp: DpValue): Modifier = width(widthDp).height(heightDp)

  fun visibleKey(key: String): Modifier = withStyle("visibleKey", key)

  fun weight(weight: Float): Modifier = withStyle("flexGrow", weight).withStyle("flexShrink", 1)

  fun weight(weight: Double): Modifier = weight(weight.toFloat())

  fun flexGrow(grow: Float): Modifier = withStyle("flexGrow", grow)

  fun flexGrow(grow: Double): Modifier = flexGrow(grow.toFloat())

  fun flexGrow(grow: Int): Modifier = flexGrow(grow.toFloat())

  fun flexShrink(shrink: Float): Modifier = withStyle("flexShrink", shrink)

  fun flexShrink(shrink: Double): Modifier = flexShrink(shrink.toFloat())

  fun flexShrink(shrink: Int): Modifier = flexShrink(shrink.toFloat())

  fun flexBasis(basis: DpValue): Modifier = withStyle("flexBasis", basis.toString())

  fun flexBasis(basisStr: String): Modifier = withStyle("flexBasis", basisStr)

  fun gap(dp: DpValue): Modifier = withStyle("gap", dp.toString())

  fun rowGap(dp: DpValue): Modifier = withStyle("rowGap", dp.toString())

  fun columnGap(dp: DpValue): Modifier = withStyle("columnGap", dp.toString())

  fun alignContent(align: String): Modifier = withStyle("alignContent", align)

  fun skewX(deg: Float): Modifier = withStyle("skewX", deg)

  fun skewY(deg: Float): Modifier = withStyle("skewY", deg)

  fun clipToBounds(clip: Boolean = true): Modifier = withStyle("clipBounds", clip.toString())

  fun clip(shape: Shape): Modifier = clipToBounds(true)

  fun border(
    width: DpValue,
    color: Color,
    shape: Shape? = null,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier {
    val borderStr =
      if (borderStyle == BorderStyle.None || width.value.toInt() == 0) {
        "none"
      } else {
        "${width} ${borderStyle.value} ${color}"
      }
    var mod = withStyle("border", Literal(borderStr))
    if (shape is RoundedCornerShape) {
      mod = mod.borderRadius(shape.topStart)
    } else if (shape is AbsoluteRoundedCornerShape) {
      mod = mod.borderRadius(shape.topLeft)
    }
    return mod
  }

  fun border(width: DpValue, color: Color, borderStyle: BorderStyle): Modifier =
    border(width, color, null, borderStyle)

  fun border(expr: AetherExpression): Modifier = withStyle("border", expr)

  fun borderDashed(width: DpValue, color: Color, shape: Shape? = null): Modifier =
    border(width, color, shape, BorderStyle.Dashed)

  fun borderNone(): Modifier = border(0.dp, Color.Transparent, null, BorderStyle.None)

  fun borderColor(color: Color): Modifier = withStyle("borderColor", Literal(color.toString()))

  fun borderTop(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderTop", Literal("${width} ${borderStyle.value} ${color}"))

  fun borderBottom(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderBottom", Literal("${width} ${borderStyle.value} ${color}"))

  fun borderLeft(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderLeft", Literal("${width} ${borderStyle.value} ${color}"))

  fun borderRight(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderRight", Literal("${width} ${borderStyle.value} ${color}"))

  fun borderStart(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderStart", Literal("${width} ${borderStyle.value} ${color}"))

  fun borderEnd(
    width: DpValue,
    color: Color,
    borderStyle: BorderStyle = BorderStyle.Solid,
  ): Modifier = withStyle("borderEnd", Literal("${width} ${borderStyle.value} ${color}"))

  fun cursor(cursor: String): Modifier = withStyle("cursor", cursor)

  fun display(value: String): Modifier = withStyle("display", value)

  /** CSS `align-items`: `"center"`, `"flex-start"`, `"flex-end"`, `"stretch"` or `"baseline"`. */
  fun alignItems(value: String): Modifier = withStyle("alignItems", value)

  /** CSS `justify-content`: `"center"`, `"flex-start"`, `"space-between"`, ... */
  fun justifyContent(value: String): Modifier = withStyle("justifyContent", value)

  fun fontSize(sp: SpValue): Modifier = withStyle("fontSize", sp.value.toInt())

  fun fontSize(sp: Int): Modifier = withStyle("fontSize", sp)

  fun color(color: Color): Modifier = withStyle("color", Literal(color.toString()))

  fun color(colorExpr: AetherExpression): Modifier = withStyle("color", colorExpr)

  fun tintColor(color: Color): Modifier = withStyle("attr:tintColor", Literal(color.toString()))

  fun tintColor(colorExpr: AetherExpression): Modifier = withStyle("attr:tintColor", colorExpr)

  fun style(style: TextStyle): Modifier {
    var mod = this
    if (style.color != null) mod = mod.color(style.color)
    if (style.fontSize != null) mod = mod.fontSize(style.fontSize)
    if (style.fontWeight != null) mod = mod.fontWeight(style.fontWeight)
    return mod
  }

  fun fontWeight(weight: Int): Modifier = withStyle("fontWeight", weight.toString())

  fun fontWeight(weight: String): Modifier = withStyle("fontWeight", weight)

  fun styleProperty(name: String, value: Any): Modifier = withStyle(name, value)

  fun attr(name: String, value: String): Modifier = withStyle("attr:$name", value)

  fun attr(name: String, value: Any): Modifier = withStyle("attr:$name", value)

  fun testTag(tag: String): Modifier = withStyle("testId", tag)

  fun transform(expression: String): Modifier = withStyle("transform", Literal(expression))

  fun transform(expression: AetherExpression): Modifier = withStyle("transform", expression)

  fun boxShadow(value: String): Modifier = withStyle("boxShadow", value)

  fun transition(value: String): Modifier = withStyle("transition", value)

  fun opacity(value: Any): Modifier = withStyle("opacity", value)

  fun scale(value: Any): Modifier = withStyle("scale", value)

  fun shadow(value: Any): Modifier = withStyle("shadow", value)

  fun aspectRatio(ratio: String): Modifier = withStyle("aspectRatio", ratio)

  fun aspectRatio(ratio: Float): Modifier = withStyle("aspectRatio", ratio.toString())

  fun id(id: String): Modifier = withStyle("id", id)

  fun className(name: String): Modifier = withStyle("className", name)

  fun semanticTag(tag: SemanticTag): Modifier = withStyle("semanticTag", tag)

  /** Marks a text node as a paragraph (`SEMANTIC_TAG_P`). */
  fun paragraph(): Modifier = withStyle("paragraph", true)

  fun a11yRole(role: String): Modifier = withStyle("a11yRole", role)

  fun a11yLabel(label: String): Modifier = withStyle("a11yLabel", label)

  fun a11yHint(hint: String): Modifier = withStyle("a11yHint", hint)

  fun colSpan(span: Int): Modifier = withStyle("attr:colspan", span)

  fun rowSpan(span: Int): Modifier = withStyle("attr:rowspan", span)

  fun scope(scope: String): Modifier = withStyle("attr:scope", scope)

  fun headers(headers: String): Modifier = withStyle("attr:headers", headers)

  fun abbr(abbr: String): Modifier = withStyle("attr:abbr", abbr)

  fun lang(lang: String): Modifier = withStyle("attr:lang", lang)

  /**
   * Scopes formatting to [tag] for this node and its subtree: `formatNumber`, `formatDateTime`,
   * `formatRelativeTime` and `formatList` calls without an explicit `locale` use it (and the node
   * gets `lang`, for fonts and screen readers). Messages still use the app language.
   */
  fun locale(tag: String): Modifier = lang(tag)

  fun dir(dir: String): Modifier = withStyle("attr:dir", dir)

  fun dir(dir: LayoutDirection): Modifier = withStyle("attr:dir", dir.name.lowercase())

  fun layoutDirection(dir: String): Modifier = withStyle("attr:dir", dir)

  fun layoutDirection(dir: LayoutDirection): Modifier = withStyle("attr:dir", dir.name.lowercase())

  fun autoMirror(mirror: Boolean = true): Modifier = withStyle("attr:autoMirror", mirror.toString())

  fun mirrorInRtl(mirror: Boolean = true): Modifier = autoMirror(mirror)

  fun encType(encType: String): Modifier = withStyle("encType", encType)

  fun formEncType(encType: String): Modifier = withStyle("formEncType", encType)

  /**
   * A submit button's native `formaction` override (web only; AE2112 drops one that resolves to
   * `"web": "grpc"`). [formMethod], [formTarget] and [formNoValidate] are the other overrides.
   */
  fun formAction(url: String): Modifier = withStyle("attr:formAction", url)

  fun formMethod(method: String): Modifier = withStyle("attr:formMethod", method)

  fun formTarget(target: String): Modifier = withStyle("attr:formTarget", target)

  fun formNoValidate(noValidate: Boolean = true): Modifier =
    withStyle("attr:formNoValidate", noValidate)

  fun infiniteAnimation(effect: InfiniteEffect, durationMs: Int = 1500): Modifier =
    withStyle("infiniteEffect", effect).withStyle("infiniteDuration", durationMs)

  fun infiniteAnimation(spec: String): Modifier = withStyle("infiniteAnimation", spec)

  // Actions (strongly typed Protobuf commands or handlers)
  fun onTap(action: AetherAction): Modifier = withStyle("action:onTap", action)

  fun onTap(action: () -> Unit): Modifier =
    withStyle("action:onTap", CommandAction(Command.getDefaultInstance()))

  fun onClick(action: AetherAction): Modifier = withStyle("action:onClick", action)

  fun onClick(action: () -> Unit): Modifier =
    withStyle("action:onClick", CommandAction(Command.getDefaultInstance()))

  fun clickable(onClick: () -> Unit): Modifier = onClick(onClick).cursor("pointer")

  fun clickable(onClick: AetherAction): Modifier = onClick(onClick).cursor("pointer")

  fun onChange(action: AetherAction): Modifier = withStyle("action:onChange", action)

  fun onChange(action: () -> Unit): Modifier =
    withStyle("action:onChange", CommandAction(Command.getDefaultInstance()))

  fun onSubmit(action: AetherAction): Modifier = withStyle("action:onSubmit", action)

  fun onSubmit(action: () -> Unit): Modifier =
    withStyle("action:onSubmit", CommandAction(Command.getDefaultInstance()))

  fun onInvalid(action: AetherAction): Modifier = withStyle("action:onInvalid", action)

  fun onBlur(action: AetherAction): Modifier = withStyle("action:onBlur", action)

  fun onFocus(action: AetherAction): Modifier = withStyle("action:onFocus", action)

  fun onKeyDown(action: AetherAction): Modifier = withStyle("action:onKeyDown", action)

  // Gestures. `onLongPress`/`onDoubleTap`/`onEndReached` lower to typed Actions
  // (the deprecated `GestureConfig` / `scroll_on_end_reached` string fields are
  // never written); `dragX`/`dragY` name the state keys a drag updates.
  fun onLongPress(action: AetherAction): Modifier = withStyle("action:onLongPress", action)

  fun onLongPress(action: () -> Unit): Modifier =
    withStyle("action:onLongPress", CommandAction(Command.getDefaultInstance()))

  // Visibility (STATE_SEMANTICS.md §11, §12, §15). `ratio` is the visible fraction that enters
  // (0 = any pixel), `exitRatio` the one that leaves (defaults to `ratio`), `dwellMs` how long
  // the node must stay visible, `once` fires at most once. `onActive` / `onInactive` elect one
  // node per visibility `group` across the app.
  fun onVisible(
    ratio: Float = 0f,
    exitRatio: Float = -1f,
    dwellMs: Int = 0,
    once: Boolean = false,
    action: () -> Unit,
  ): Modifier = withStyle("action:onVisible", CommandAction(Command.getDefaultInstance()))

  fun onHidden(
    ratio: Float = 0f,
    exitRatio: Float = -1f,
    dwellMs: Int = 0,
    once: Boolean = false,
    action: () -> Unit,
  ): Modifier = withStyle("action:onHidden", CommandAction(Command.getDefaultInstance()))

  fun onActive(
    group: String = "",
    ratio: Float = 0f,
    exitRatio: Float = -1f,
    action: () -> Unit,
  ): Modifier = withStyle("action:onActive", CommandAction(Command.getDefaultInstance()))

  fun onInactive(
    group: String = "",
    ratio: Float = 0f,
    exitRatio: Float = -1f,
    action: () -> Unit,
  ): Modifier = withStyle("action:onInactive", CommandAction(Command.getDefaultInstance()))

  // Rich text (milestone 2). On an inline span inside text, `onClick` / `onLongPress` and a
  // rounded `background` apply to that run of the text.
  /** CSS `text-decoration-style`: `solid`, `dotted`, `dashed`, `double` or `wavy`. */
  fun textDecorationStyle(style: String): Modifier = withStyle("textDecorationStyle", style)

  /** CSS `font-variation-settings`, e.g. `"\"wght\" 650, \"wdth\" 75"`. */
  fun fontVariationSettings(settings: String): Modifier =
    withStyle("fontVariationSettings", settings)

  /** Where cut-off text is cut: `end`, `start`, `middle` or `end-at-word`. */
  fun textTruncation(mode: String): Modifier = withStyle("textTruncation", mode)

  /** Shrink-to-fit font size: `"<min> <max> [step]"` or a comma list of candidate sizes. */
  fun autoSize(spec: String): Modifier = withStyle("autoSize", spec)

  fun onDoubleTap(action: AetherAction): Modifier = withStyle("action:onDoubleTap", action)

  fun onDoubleTap(action: () -> Unit): Modifier =
    withStyle("action:onDoubleTap", CommandAction(Command.getDefaultInstance()))

  fun onEndReached(action: AetherAction): Modifier = withStyle("action:onEndReached", action)

  fun onEndReached(action: () -> Unit): Modifier =
    withStyle("action:onEndReached", CommandAction(Command.getDefaultInstance()))

  fun onDragStart(action: AetherAction): Modifier = withStyle("action:onDragStart", action)

  fun onDragStart(action: () -> Unit): Modifier =
    withStyle("action:onDragStart", CommandAction(Command.getDefaultInstance()))

  fun onDragEnter(action: AetherAction): Modifier = withStyle("action:onDragEnter", action)

  fun onDragOver(action: AetherAction): Modifier = withStyle("action:onDragOver", action)

  fun onDragLeave(action: AetherAction): Modifier = withStyle("action:onDragLeave", action)

  fun onDragEnd(action: AetherAction): Modifier = withStyle("action:onDragEnd", action)

  fun onDragEnd(action: () -> Unit): Modifier =
    withStyle("action:onDragEnd", CommandAction(Command.getDefaultInstance()))

  // Swipes travel as `onDragEnd` guarded on `$event.direction` (`onSwipe`: any direction). The
  // handler's parameter (or `it`) is the [SwipeEvent].
  fun onSwipe(action: AetherAction): Modifier = withStyle("action:onSwipe", action)

  fun onSwipe(action: (SwipeEvent) -> Unit): Modifier =
    withStyle("action:onSwipe", CommandAction(Command.getDefaultInstance()))

  fun onSwipeLeft(action: AetherAction): Modifier = withStyle("action:onSwipeLeft", action)

  fun onSwipeLeft(action: (SwipeEvent) -> Unit): Modifier =
    withStyle("action:onSwipeLeft", CommandAction(Command.getDefaultInstance()))

  fun onSwipeRight(action: AetherAction): Modifier = withStyle("action:onSwipeRight", action)

  fun onSwipeRight(action: (SwipeEvent) -> Unit): Modifier =
    withStyle("action:onSwipeRight", CommandAction(Command.getDefaultInstance()))

  fun onSwipeUp(action: AetherAction): Modifier = withStyle("action:onSwipeUp", action)

  fun onSwipeUp(action: (SwipeEvent) -> Unit): Modifier =
    withStyle("action:onSwipeUp", CommandAction(Command.getDefaultInstance()))

  fun onSwipeDown(action: AetherAction): Modifier = withStyle("action:onSwipeDown", action)

  fun onSwipeDown(action: (SwipeEvent) -> Unit): Modifier =
    withStyle("action:onSwipeDown", CommandAction(Command.getDefaultInstance()))

  fun onDrop(action: AetherAction): Modifier = withStyle("action:onDrop", action)

  // Media events. The handler's parameter (or `it`) is the [MediaEvent].
  fun onTimeUpdate(action: AetherAction): Modifier = withStyle("action:onTimeUpdate", action)

  fun onTimeUpdate(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onTimeUpdate", CommandAction(Command.getDefaultInstance()))

  fun onLoadedMetadata(action: AetherAction): Modifier =
    withStyle("action:onLoadedMetadata", action)

  fun onLoadedMetadata(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onLoadedMetadata", CommandAction(Command.getDefaultInstance()))

  fun onEnded(action: AetherAction): Modifier = withStyle("action:onEnded", action)

  fun onEnded(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onEnded", CommandAction(Command.getDefaultInstance()))

  fun onPlay(action: AetherAction): Modifier = withStyle("action:onPlay", action)

  fun onPlay(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onPlay", CommandAction(Command.getDefaultInstance()))

  fun onPause(action: AetherAction): Modifier = withStyle("action:onPause", action)

  fun onPause(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onPause", CommandAction(Command.getDefaultInstance()))

  fun onWaiting(action: AetherAction): Modifier = withStyle("action:onWaiting", action)

  fun onWaiting(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onWaiting", CommandAction(Command.getDefaultInstance()))

  fun onPlaying(action: AetherAction): Modifier = withStyle("action:onPlaying", action)

  fun onPlaying(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onPlaying", CommandAction(Command.getDefaultInstance()))

  fun onFullscreenChange(action: AetherAction): Modifier =
    withStyle("action:onFullscreenChange", action)

  fun onFullscreenChange(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onFullscreenChange", CommandAction(Command.getDefaultInstance()))

  /** Picture-in-picture entered or left (`$event.pip`). */
  fun onPipChange(action: AetherAction): Modifier = withStyle("action:onPipChange", action)

  fun onPipChange(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onPipChange", CommandAction(Command.getDefaultInstance()))

  /** Remote playback connected or disconnected (`$event.remote`, `$event.deviceName`). */
  fun onRemotePlaybackChange(action: AetherAction): Modifier =
    withStyle("action:onRemotePlaybackChange", action)

  fun onRemotePlaybackChange(action: (MediaEvent) -> Unit): Modifier =
    withStyle("action:onRemotePlaybackChange", CommandAction(Command.getDefaultInstance()))

  /** Next / previous from remote, headset and lock-screen controls (session owner only). */
  fun onNextTrack(action: AetherAction): Modifier = withStyle("action:onNextTrack", action)

  fun onNextTrack(action: () -> Unit): Modifier =
    withStyle("action:onNextTrack", CommandAction(Command.getDefaultInstance()))

  fun onPreviousTrack(action: AetherAction): Modifier = withStyle("action:onPreviousTrack", action)

  fun onPreviousTrack(action: () -> Unit): Modifier =
    withStyle("action:onPreviousTrack", CommandAction(Command.getDefaultInstance()))

  /** Foreground push notification handler (`notifications.foreground: "action"`, §25). */
  fun onNotification(action: AetherAction): Modifier = withStyle("action:onNotification", action)

  fun onNotification(action: (NotificationEvent) -> Unit): Modifier =
    withStyle("action:onNotification", CommandAction(Command.getDefaultInstance()))

  fun dragX(stateKey: String): Modifier = withStyle("dragXKey", stateKey)

  fun dragY(stateKey: String): Modifier = withStyle("dragYKey", stateKey)

  fun draggable(enabled: Boolean = true): Modifier = withStyle("draggable", enabled)

  // Accessibility state (distinct from `hidden`, which removes the node from layout).
  fun a11yHidden(hidden: Boolean = true): Modifier = withStyle("a11yHidden", hidden)

  fun a11yLive(mode: String): Modifier = withStyle("a11yLive", mode)

  fun a11yExpanded(expanded: Boolean = true): Modifier = withStyle("a11yExpanded", expanded)

  fun a11yIsContainer(merge: Boolean = true): Modifier = withStyle("a11yIsContainer", merge)

  fun hidden(hidden: Boolean = true): Modifier = withStyle("hidden", hidden)

  fun inert(inert: Boolean = true): Modifier = withStyle("inert", inert)

  // Analytics (visual-element tracking).
  fun tracking(
    id: String,
    type: String = "",
    description: String = "",
    payload: String = "",
  ): Modifier {
    var m = withStyle("trackingId", id)
    if (type.isNotEmpty()) m = m.withStyle("trackingType", type)
    if (description.isNotEmpty()) m = m.withStyle("trackingDescription", description)
    if (payload.isNotEmpty()) m = m.withStyle("loggingPayload", payload)
    return m
  }

  fun trackingId(id: String): Modifier = withStyle("trackingId", id)

  fun trackingType(type: String): Modifier = withStyle("trackingType", type)

  fun trackingDescription(description: String): Modifier =
    withStyle("trackingDescription", description)

  fun loggingPayload(payload: String): Modifier = withStyle("loggingPayload", payload)

  /** Named entrance/loop animation, e.g. `animation("fade-in", durationMs = 300)`. */
  fun animation(
    name: String,
    durationMs: Int = 300,
    delayMs: Int = 0,
    curve: String = "",
    repeat: Any? = null,
    direction: String = "",
  ): Modifier =
    withStyle("animation", name)
      .withStyle("animationDurationMs", durationMs)
      .withStyle("animationDelayMs", delayMs)
      .withStyle("animationCurve", curve)
      .withStyle("animationRepeat", repeat ?: "")
      .withStyle("animationDirection", direction)

  fun focusRequester(focusRequester: FocusRequester): Modifier = this

  fun semantics(
    mergeDescendants: Boolean = false,
    properties: SemanticsPropertyReceiver.() -> Unit = {},
  ): Modifier = this

  fun combinedClickable(
    enabled: Boolean = true,
    onClickLabel: String? = null,
    role: Any? = null,
    onLongClick: (() -> Unit)? = null,
    onDoubleClick: (() -> Unit)? = null,
    onClick: () -> Unit = {},
  ): Modifier = this

  fun pointerInput(key1: Any?, block: PointerInputScope.() -> Unit = {}): Modifier = this

  fun pointerInput(key1: Any?, key2: Any?, block: PointerInputScope.() -> Unit = {}): Modifier = this

  fun scale(scale: Float): Modifier = withStyle("transform", "scale($scale)")

  fun rotate(degrees: Float): Modifier = withStyle("transform", "rotate(${degrees}deg)")
}

interface SemanticsPropertyReceiver {
  var contentDescription: String
  var heading: Boolean
}

interface PointerInputScope {
  suspend fun detectTapGestures(
    onDoubleTap: ((Any) -> Unit)? = null,
    onLongPress: ((Any) -> Unit)? = null,
    onPress: ((Any) -> Unit)? = null,
    onTap: ((Any) -> Unit)? = null,
  ) {}

  suspend fun detectDragGestures(
    onDragStart: ((Any) -> Unit)? = null,
    onDragEnd: (() -> Unit)? = null,
    onDragCancel: (() -> Unit)? = null,
    onDrag: ((Any, Any) -> Unit)? = null,
  ) {}
}

// Scoped modifier extensions
fun Modifier.align(alignment: Alignment.Horizontal): Modifier =
  this.withStyle("alignSelf", alignment.value)

fun Modifier.align(alignment: Alignment.Vertical): Modifier =
  this.withStyle("alignSelf", alignment.value)

fun Modifier.align(alignment: Alignment): Modifier = this.withStyle("alignSelf", alignment.value)

fun Modifier.alignSelf(alignment: String): Modifier = this.withStyle("alignSelf", alignment)
