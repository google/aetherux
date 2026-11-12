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

// Top-level and receiver composable builders.

// =========================================================================
// TOP-LEVEL & RECEIVER COMPOSABLE BUILDERS
// =========================================================================

@Composable
fun Column(
  modifier: Modifier = Modifier,
  verticalArrangement: Arrangement = Arrangement.Top,
  horizontalAlignment: Alignment.Horizontal = Alignment.Start,
  content: ColumnScope.() -> Unit = {},
): ColumnNode {
  var mod = modifier
  if (verticalArrangement.gap != null) {
    mod = mod.gap(verticalArrangement.gap)
  }
  if (
    verticalArrangement != Arrangement.Top &&
      verticalArrangement != Arrangement.Start &&
      verticalArrangement.value.isNotEmpty()
  ) {
    mod = mod.withStyle("justifyContent", verticalArrangement.value)
  }
  if (horizontalAlignment != Alignment.Start) {
    mod = mod.withStyle("alignItems", horizontalAlignment.value)
  }
  val node = ColumnNode(mod)
  node.content()
  return node
}

@Composable
fun Row(
  modifier: Modifier = Modifier,
  horizontalArrangement: Arrangement = Arrangement.Start,
  verticalAlignment: Alignment.Vertical = Alignment.Top,
  content: RowScope.() -> Unit = {},
): RowNode {
  var mod = modifier
  if (horizontalArrangement.gap != null) {
    mod = mod.gap(horizontalArrangement.gap)
  }
  if (horizontalArrangement != Arrangement.Start && horizontalArrangement.value.isNotEmpty()) {
    mod = mod.withStyle("justifyContent", horizontalArrangement.value)
  }
  if (verticalAlignment != Alignment.Top) {
    mod = mod.withStyle("alignItems", verticalAlignment.value)
  }
  val node = RowNode(mod)
  node.content()
  return node
}

@Composable
fun Box(
  modifier: Modifier = Modifier,
  contentAlignment: Alignment = Alignment.TopStart,
  content: BoxScope.() -> Unit = {},
): BoxNode {
  var mod = modifier
  if (contentAlignment != Alignment.TopStart) {
    val (align, justify) = contentAlignment.toBoxFlexAlignments()
    if (align.isNotEmpty()) mod = mod.withStyle("alignItems", align)
    if (justify.isNotEmpty()) mod = mod.withStyle("justifyContent", justify)
  }
  val node = BoxNode(mod)
  node.content()
  return node
}

@Composable
fun Spacer(
  modifier: Modifier = Modifier,
  width: DpValue? = null,
  height: DpValue? = null,
): SpacerNode = SpacerNode(width, height, modifier)

@Composable fun Divider(modifier: Modifier = Modifier): BoxNode = BoxNode(modifier.className("hr"))

@Composable fun HorizontalDivider(modifier: Modifier = Modifier): BoxNode = Divider(modifier)

@Composable
fun VerticalDivider(modifier: Modifier = Modifier): BoxNode = Divider(modifier.className("vr"))

@Composable fun Hr(modifier: Modifier = Modifier): BoxNode = Divider(modifier)

/**
 * A text. [attributed] is a dynamic attributed string: the text and its runs as one runtime value,
 * `{"t": text, "r": [run, ...]}` (aether_common::attributed), which replaces [text].
 */
@Composable
fun Text(
  text: Any = "",
  modifier: Modifier = Modifier,
  color: Color? = null,
  fontSize: SpValue? = null,
  fontWeight: Any? = null,
  fontStyle: Any? = null,
  fontFamily: Any? = null,
  textAlign: Any? = null,
  textDecoration: Any? = null,
  overflow: Any? = null,
  letterSpacing: SpValue? = null,
  lineHeight: SpValue? = null,
  softWrap: Boolean = true,
  style: TextStyle? = null,
  maxLines: Any? = null,
  attributed: Any? = null,
): TextNode =
  TextNode(
    text,
    modifier,
    color,
    fontSize,
    fontWeight?.toString(),
    style,
    maxLines?.toString(),
  )

@Composable
fun Paragraph(
  text: Any,
  modifier: Modifier = Modifier,
  color: Color? = null,
  fontSize: SpValue? = null,
  fontWeight: String? = null,
  style: TextStyle? = null,
  maxLines: String? = null,
): TextNode = TextNode(text, modifier.className("p"), color, fontSize, fontWeight, style, maxLines)

@Composable fun P(text: Any, modifier: Modifier = Modifier): TextNode = Paragraph(text, modifier)

@Composable
fun Strong(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("strong"))

@Composable fun Bold(text: Any, modifier: Modifier = Modifier): TextNode = Strong(text, modifier)

@Composable
fun Emphasis(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("em"))

@Composable
fun Italic(text: Any, modifier: Modifier = Modifier): TextNode = Emphasis(text, modifier)

@Composable
fun Underline(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("u"))

@Composable
fun Strikethrough(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("s"))

@Composable
fun Del(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("del"))

@Composable
fun Code(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("code"))

@Composable
fun Pre(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("pre"))

@Composable
fun Small(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("small"))

@Composable
fun Mark(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("mark"))

@Composable
fun Kbd(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("kbd"))

@Composable
fun Blockquote(modifier: Modifier = Modifier, content: BoxScope.() -> Unit = {}): BoxNode {
  val node = BoxNode(modifier.className("blockquote"))
  node.content()
  return node
}

@Composable
fun H1(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h1"))

@Composable
fun H2(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h2"))

@Composable
fun H3(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h3"))

@Composable
fun H4(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h4"))

@Composable
fun H5(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h5"))

@Composable
fun H6(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("ae-h6"))

@Composable
fun Button(
  onClick: AetherAction,
  modifier: Modifier = Modifier,
  variant: ComponentVariant = ComponentVariant.Unspecified,
  size: ComponentSize = ComponentSize.Unspecified,
  id: String? = null,
  a11yLabel: String? = null,
  a11yHint: String? = null,
  type: String? = null,
  formEncType: String? = null,
  disabled: Boolean = false,
  content: BoxScope.() -> Unit = {},
): ButtonNode {
  var mod = if (id != null) modifier.id(id) else modifier
  if (!formEncType.isNullOrEmpty()) mod = mod.formEncType(formEncType)
  val button =
    ButtonNode(
      variant = variant,
      size = size,
      onClick = onClick,
      modifier = mod,
      buttonType = type,
      disabled = disabled,
    )
  if (a11yLabel != null) button.attributes["a11yLabel"] = a11yLabel
  if (a11yHint != null) button.attributes["a11yHint"] = a11yHint
  val box = BoxNode()
  box.content()
  button.addChild(box)
  return button
}

@Composable
fun Button(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  variant: ComponentVariant = ComponentVariant.Unspecified,
  size: ComponentSize = ComponentSize.Unspecified,
  id: String? = null,
  a11yLabel: String? = null,
  a11yHint: String? = null,
  type: String? = null,
  formEncType: String? = null,
  disabled: Boolean = false,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(
    CommandAction(Command.getDefaultInstance()),
    modifier,
    variant,
    size,
    id,
    a11yLabel,
    a11yHint,
    type,
    formEncType,
    disabled,
    content,
  )

@Composable
fun Input(
  value: Any = "",
  onValueChange: ((Any) -> Unit)? = null,
  modifier: Modifier = Modifier,
  name: String? = null,
  placeholder: String = "",
  type: String = "text",
  syncTrigger: Any? = null,
  multiline: Boolean = false,
  rules: List<ValidationRuleSpec>? = null,
  pattern: String? = null,
  title: String? = null,
  required: Boolean = false,
  syncDebounce: Int? = null,
  readOnly: Boolean = false,
  autoFocus: Boolean = false,
  disabled: Boolean = false,
  minLength: Int? = null,
  maxLength: Int? = null,
  onKeyDown: AetherAction? = null,
): InputNode {
  val valExpr =
    when (value) {
      is AetherExpression -> value
      is String -> Literal(value)
      else -> Literal("'$value'")
    }
  val syncExpr =
    when (syncTrigger) {
      is AetherExpression -> syncTrigger
      is String -> Literal(syncTrigger)
      else -> null
    }
  var mod = if (type != "text") modifier.withStyle("attr:type", type) else modifier
  if (name != null) mod = mod.attr("name", name)
  if (syncDebounce != null) mod = mod.withStyle("syncDebounce", syncDebounce)
  if (readOnly) mod = mod.withStyle("readOnly", true)
  if (autoFocus) mod = mod.withStyle("autoFocus", true)
  if (disabled) mod = mod.withStyle("disabled", true)
  if (minLength != null) mod = mod.withStyle("minLength", minLength)
  if (maxLength != null) mod = mod.withStyle("maxLength", maxLength)
  if (onKeyDown != null) mod = mod.onKeyDown(onKeyDown)
  return InputNode(
    placeholder = placeholder,
    stateKey = "",
    valueExpr = valExpr,
    syncTriggerExpr = syncExpr,
    multiline = multiline,
    rules = rules,
    modifier = mod,
    pattern = pattern,
    title = title,
    required = required,
    onValueChange = onValueChange,
  )
}

@Composable
fun Image(
  src: Any = "",
  alt: String = "",
  width: DpValue? = null,
  height: DpValue? = null,
  modifier: Modifier = Modifier,
  contentScale: ContentScale? = null,
  zoomable: Boolean = false,
  gallery: String? = null,
  url: Any? = null,
  loading: String? = null,
  objectFit: String? = null,
  autoMirror: Boolean = false,
  mirrorInRtl: Boolean = false,
): ImageNode {
  var mod = modifier
  if (loading != null) mod = mod.attr("loading", loading)
  if (objectFit != null) mod = mod.attr("objectFit", objectFit)
  if (autoMirror || mirrorInRtl) mod = mod.autoMirror(true)
  return ImageNode(
    src = url ?: src,
    alt = alt,
    widthDp = width,
    heightDp = height,
    modifier = mod,
    contentScale = contentScale,
    zoomable = zoomable,
    gallery = gallery,
  )
}

@Composable
fun ScrollView(
  virtual: Boolean? = null,
  itemHeight: Int? = null,
  overscan: Int? = null,
  modifier: Modifier = Modifier,
  onEndReached: AetherAction? = null,
  endReachedThreshold: Float? = null,
  isLoadingKey: String = "",
  content: ScrollViewNode.() -> Unit = {},
): ScrollViewNode {
  val node =
    ScrollViewNode(
      virtual,
      itemHeight,
      overscan,
      modifier,
      onEndReached,
      endReachedThreshold,
      isLoadingKey,
    )
  node.content()
  return node
}

/**
 * A form. [onSubmit] (usually a `serverAction`) is how it submits on every platform. [action],
 * [method] and [noValidate] are the native HTML attributes, read only by the web: [action] is the
 * no-JavaScript fallback a browser posts to before the page hydrates. An [action] that resolves to
 * `"web": "grpc"` in `endpoints` is dropped with AE2112, since a browser cannot post a form to a
 * gRPC endpoint.
 */
@Composable
fun Form(
  modifier: Modifier = Modifier,
  id: String? = null,
  encType: String = "",
  onSubmit: AetherAction? = null,
  action: String = "",
  method: String = "",
  noValidate: Boolean = false,
  content: FormNode.() -> Unit = {},
): FormNode {
  var m = if (id != null) modifier.id(id) else modifier
  if (encType.isNotEmpty()) m = m.encType(encType)
  if (action.isNotEmpty()) m = m.attr("action", action)
  if (method.isNotEmpty()) m = m.attr("method", method)
  if (noValidate) m = m.attr("noValidate", true)
  val node = FormNode(m, onSubmit)
  node.content()
  return node
}

@Composable
fun Checkbox(
  checked: Any = false,
  name: String? = null,
  required: Boolean = false,
  modifier: Modifier = Modifier,
  onChange: AetherAction? = null,
): CheckboxNode {
  val expr = if (checked is AetherExpression) checked else Literal(checked.toString())
  var m = modifier
  if (name != null) m = m.attr("name", name)
  if (required) m = m.attr("required", true)
  if (onChange != null) m = m.onChange(onChange)
  return CheckboxNode(expr, m)
}

@Composable
fun Switch(
  checked: Any = false,
  name: String? = null,
  required: Boolean = false,
  modifier: Modifier = Modifier,
  onChange: AetherAction? = null,
): SwitchNode {
  val expr = if (checked is AetherExpression) checked else Literal(checked.toString())
  var m = modifier
  if (name != null) m = m.attr("name", name)
  if (required) m = m.attr("required", true)
  if (onChange != null) m = m.onChange(onChange)
  return SwitchNode(expr, m)
}

@Composable
fun Slider(
  value: Any = 0,
  name: String? = null,
  min: Any? = null,
  max: Any? = null,
  step: Any? = null,
  modifier: Modifier = Modifier,
  onChange: AetherAction? = null,
): SliderNode {
  val expr = if (value is AetherExpression) value else Literal(value.toString())
  var m = modifier
  if (name != null) m = m.attr("name", name)
  if (onChange != null) m = m.onChange(onChange)
  return SliderNode(expr, min, max, step, m)
}

@Composable
fun RadioButton(
  selected: Any? = null,
  value: String? = null,
  name: String? = null,
  modifier: Modifier = Modifier,
): RadioButtonNode {
  val selExpr =
    when (selected) {
      is AetherExpression -> selected
      is String -> Literal(selected)
      null -> null
      else -> Literal("'$selected'")
    }
  return RadioButtonNode(selExpr, value, name, modifier)
}

@Composable
fun Radio(
  selected: Any? = null,
  value: String? = null,
  name: String? = null,
  modifier: Modifier = Modifier,
): RadioButtonNode = RadioButton(selected, value, name, modifier)

@Composable
fun Select(
  value: Any? = null,
  name: String? = null,
  multiple: Boolean = false,
  disabled: Boolean = false,
  modifier: Modifier = Modifier,
  content: ColumnScope.() -> Unit = {},
): SelectNode {
  val valExpr =
    when (value) {
      is AetherExpression -> value
      is String -> Literal(value)
      null -> null
      else -> Literal("'$value'")
    }
  val node = SelectNode(valExpr, name, multiple, disabled, modifier)
  val col = ColumnNode()
  col.content()
  node.addChild(col)
  return node
}

@Composable
fun Option(
  value: String = "",
  selected: Boolean = false,
  disabled: Boolean = false,
  modifier: Modifier = Modifier,
  content: TextNode.() -> Unit = {},
): OptionNode {
  val node = OptionNode(value, selected, disabled, modifier)
  val textNode = TextNode("")
  textNode.content()
  node.addChild(textNode)
  return node
}

@Composable
fun OptGroup(
  label: String = "",
  disabled: Boolean = false,
  modifier: Modifier = Modifier,
  content: ColumnScope.() -> Unit = {},
): OptGroupNode {
  val node = OptGroupNode(label, disabled, modifier)
  val col = ColumnNode()
  col.content()
  node.addChild(col)
  return node
}

@Composable
fun Label(
  forId: String? = null,
  `for`: String? = null,
  modifier: Modifier = Modifier,
  content: TextNode.() -> Unit = {},
): LabelNode {
  val targetFor = `for` ?: forId
  val node = LabelNode(targetFor, modifier)
  val textNode = TextNode("")
  textNode.content()
  node.addChild(textNode)
  return node
}

@Composable
fun FieldSet(
  disabled: Boolean = false,
  modifier: Modifier = Modifier,
  content: ColumnScope.() -> Unit = {},
): FieldSetNode {
  val node = FieldSetNode(disabled, modifier)
  val col = ColumnNode()
  col.content()
  node.addChild(col)
  return node
}

@Composable
fun Legend(modifier: Modifier = Modifier, content: TextNode.() -> Unit = {}): LegendNode {
  val node = LegendNode(modifier)
  val textNode = TextNode("")
  textNode.content()
  node.addChild(textNode)
  return node
}

@Composable
fun DataList(
  id: String = "",
  modifier: Modifier = Modifier,
  content: ColumnScope.() -> Unit = {},
): DataListNode {
  val node = DataListNode(id, modifier)
  val col = ColumnNode()
  col.content()
  node.addChild(col)
  return node
}

@Composable
fun Output(
  name: String? = null,
  forId: String? = null,
  `for`: String? = null,
  modifier: Modifier = Modifier,
  content: TextNode.() -> Unit = {},
): OutputNode {
  val targetFor = `for` ?: forId
  val node = OutputNode(name, targetFor, modifier)
  val textNode = TextNode("")
  textNode.content()
  node.addChild(textNode)
  return node
}

@Composable
fun TextArea(
  placeholder: String = "",
  stateKey: String = "",
  value: Any? = null,
  name: String? = null,
  required: Boolean = false,
  rows: Int? = null,
  cols: Int? = null,
  minlength: Int? = null,
  maxlength: Int? = null,
  readonly: Boolean = false,
  disabled: Boolean = false,
  autofocus: Boolean = false,
  modifier: Modifier = Modifier,
): TextAreaNode {
  val valExpr =
    when (value) {
      is AetherExpression -> value
      is String -> Literal(value)
      null -> null
      else -> Literal("'$value'")
    }
  var mod = modifier
  if (name != null) mod = mod.attr("name", name)
  if (required) mod = mod.attr("required", true)
  return TextAreaNode(
    placeholder,
    stateKey,
    valExpr,
    rows,
    cols,
    minlength,
    maxlength,
    readonly,
    disabled,
    autofocus,
    mod,
  )
}

@Composable
fun DatePicker(
  value: Any? = null,
  name: String? = null,
  required: Boolean = false,
  min: String? = null,
  max: String? = null,
  modifier: Modifier = Modifier,
): DatePickerNode {
  val valExpr =
    when (value) {
      is AetherExpression -> value
      is String -> Literal(value)
      null -> null
      else -> Literal("'$value'")
    }
  var mod = modifier
  if (name != null) mod = mod.attr("name", name)
  if (required) mod = mod.attr("required", true)
  return DatePickerNode(valExpr, min, max, mod)
}

@Composable
fun Details(
  open: Boolean = false,
  modifier: Modifier = Modifier,
  content: DetailsNode.() -> Unit = {},
): DetailsNode {
  val node = DetailsNode(open, modifier)
  node.content()
  return node
}

@Composable
fun Summary(
  text: Any? = null,
  modifier: Modifier = Modifier,
  content: (SummaryNode.() -> Unit)? = null,
): SummaryNode {
  val node = SummaryNode(modifier)
  if (text != null) node.addChild(TextNode(text))
  if (content != null) node.content()
  return node
}

@Composable
fun ProgressBar(
  value: Any? = null,
  max: Double = 1.0,
  modifier: Modifier = Modifier,
): ProgressBarNode = ProgressBarNode(value, max, modifier)

/**
 * A spinner: the progress indicator drawn as a ring (JSX's `<ActivityIndicator>`), indeterminate
 * without a [value]. [size] picks its diameter (`Sm` 20, `Lg` 36, ...).
 */
@Composable
fun ActivityIndicator(
  value: Any? = null,
  max: Double = 100.0,
  size: ComponentSize = ComponentSize.Unspecified,
  modifier: Modifier = Modifier,
): ProgressBarNode = ProgressBarNode(value, max, modifier)

@Composable
fun Gauge(
  value: Any = 0.0,
  min: Double = 0.0,
  max: Double = 1.0,
  low: Double? = null,
  high: Double? = null,
  optimum: Double? = null,
  modifier: Modifier = Modifier,
): GaugeNode = GaugeNode(value, min, max, low, high, optimum, modifier)

@Composable
fun Video(
  src: Any = "",
  poster: String = "",
  recycler: Boolean = false,
  autoPlay: Boolean = false,
  autoplay: Boolean = false,
  controls: Boolean = true,
  muted: Boolean = false,
  loop: Boolean = false,
  playsInline: Boolean = false,
  playbackRate: Float = 1.0f,
  mediaSession: MediaSession? = null,
  background: MediaBackground = MediaBackground.None,
  pip: Pip = Pip.None,
  remotePlayback: Boolean = false,
  modifier: Modifier = Modifier,
): VideoNode {
  var mod = modifier
  if (playsInline) mod = mod.attr("playsInline", "true")
  if (playbackRate != 1.0f) mod = mod.attr("playbackRate", playbackRate.toString())
  return VideoNode(
    src,
    poster,
    recycler,
    autoPlay,
    autoplay,
    controls,
    muted,
    loop,
    mod,
    playbackRate,
    mediaSession,
    background,
    pip,
    remotePlayback,
  )
}

@Composable
fun Audio(
  src: Any = "",
  controls: Boolean = true,
  loop: Boolean = false,
  autoPlay: Boolean = false,
  autoplay: Boolean = false,
  muted: Boolean = false,
  preload: String? = null,
  mediaSession: MediaSession? = null,
  background: MediaBackground = MediaBackground.None,
  remotePlayback: Boolean = false,
  modifier: Modifier = Modifier,
): AudioNode {
  var mod = modifier
  if (preload != null) mod = mod.attr("preload", preload)
  return AudioNode(
    src,
    controls,
    loop,
    autoPlay,
    autoplay,
    muted,
    mod,
    mediaSession,
    background,
    remotePlayback,
  )
}

@Composable
fun Canvas(
  width: Any? = null,
  height: Any? = null,
  animate: Any? = null,
  playing: Any? = null,
  targetFps: Int? = null,
  fps: Int? = null,
  watch: List<String> = emptyList(),
  watchKeys: List<String> = emptyList(),
  draw: Any? = null,
  onDraw: Any? = null,
  drawFn: String? = null,
  code: String? = null,
  drawExpr: Any? = null,
  canvasCommands: Any? = null,
  fallbackText: String? = null,
  modifier: Modifier = Modifier,
  content: AetherNode.() -> Unit = {},
): CanvasNode {
  val node =
    CanvasNode(draw ?: onDraw ?: drawFn ?: code ?: drawExpr ?: canvasCommands ?: "", modifier)
  node.content()
  return node
}

@Composable
fun HTML(sourceHTML: String, modifier: Modifier = Modifier): HTMLNode =
  HTMLNode(sourceHTML, modifier)

@Composable
fun Html(sourceHTML: String, modifier: Modifier = Modifier): HTMLNode =
  HTMLNode(sourceHTML, modifier)

@Composable
fun html(sourceHTML: String, modifier: Modifier = Modifier): HTMLNode =
  HTMLNode(sourceHTML, modifier)

@Composable
fun Svg(
  viewBox: String? = null,
  width: Any? = null,
  height: Any? = null,
  preserveAspectRatio: String? = null,
  animate: Any? = null,
  playing: Any? = null,
  targetFps: Int? = null,
  fps: Int? = null,
  modifier: Modifier = Modifier,
  content: SvgNode.() -> Unit = {},
): SvgNode {
  val node =
    SvgNode(
      viewBox = viewBox,
      width = width,
      height = height,
      preserveAspectRatio = preserveAspectRatio,
      animate = animate ?: playing,
      targetFps = targetFps ?: fps,
      modifier = modifier,
    )
  node.content()
  return node
}

// Table Composables
@Composable
fun Table(modifier: Modifier = Modifier, content: TableNode.() -> Unit = {}): TableNode {
  val node = TableNode(modifier)
  node.content()
  return node
}

@Composable
fun Thead(modifier: Modifier = Modifier, content: TheadNode.() -> Unit = {}): TheadNode {
  val node = TheadNode(modifier)
  node.content()
  return node
}

@Composable
fun Tbody(modifier: Modifier = Modifier, content: TbodyNode.() -> Unit = {}): TbodyNode {
  val node = TbodyNode(modifier)
  node.content()
  return node
}

@Composable
fun Tfoot(modifier: Modifier = Modifier, content: TfootNode.() -> Unit = {}): TfootNode {
  val node = TfootNode(modifier)
  node.content()
  return node
}

@Composable
fun Tr(modifier: Modifier = Modifier, content: TableRowNode.() -> Unit = {}): TableRowNode {
  val node = TableRowNode(modifier)
  node.content()
  return node
}

@Composable
fun Th(modifier: Modifier = Modifier, content: TableHeaderNode.() -> Unit = {}): TableHeaderNode {
  val node = TableHeaderNode(modifier)
  node.content()
  return node
}

@Composable
fun Td(modifier: Modifier = Modifier, content: TableCellNode.() -> Unit = {}): TableCellNode {
  val node = TableCellNode(modifier)
  node.content()
  return node
}

@Composable
fun TableCaption(
  modifier: Modifier = Modifier,
  content: TableCaptionNode.() -> Unit = {},
): TableCaptionNode {
  val node = TableCaptionNode(modifier)
  node.content()
  return node
}

@Composable
fun ColGroup(modifier: Modifier = Modifier, content: ColGroupNode.() -> Unit = {}): ColGroupNode {
  val node = ColGroupNode(modifier)
  node.content()
  return node
}

@Composable fun Col(modifier: Modifier = Modifier): ColNode = ColNode(modifier)

// List Composables
@Composable
fun Ul(modifier: Modifier = Modifier, content: ColumnScope.() -> Unit = {}): ColumnNode =
  Column(modifier.semanticTag(SemanticTag.SEMANTIC_TAG_UL), content = content)

@Composable
fun Ol(modifier: Modifier = Modifier, content: ColumnScope.() -> Unit = {}): ColumnNode =
  Column(modifier.semanticTag(SemanticTag.SEMANTIC_TAG_OL), content = content)

@Composable
fun Li(modifier: Modifier = Modifier, content: BoxScope.() -> Unit = {}): BoxNode =
  Box(modifier.semanticTag(SemanticTag.SEMANTIC_TAG_LI), content = content)

@Composable
fun Dl(modifier: Modifier = Modifier, content: ColumnScope.() -> Unit = {}): ColumnNode =
  Column(modifier.semanticTag(SemanticTag.SEMANTIC_TAG_DL), content = content)

@Composable
fun Dt(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.semanticTag(SemanticTag.SEMANTIC_TAG_DT))

@Composable
fun Dd(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.semanticTag(SemanticTag.SEMANTIC_TAG_DD))

@Composable
fun UnorderedList(modifier: Modifier = Modifier, content: ColumnScope.() -> Unit = {}): ColumnNode =
  Ul(modifier, content)

@Composable
fun OrderedList(modifier: Modifier = Modifier, content: ColumnScope.() -> Unit = {}): ColumnNode =
  Ol(modifier, content)

@Composable
fun ListItem(modifier: Modifier = Modifier, content: BoxScope.() -> Unit = {}): BoxNode =
  Li(modifier, content)

// Interactive & Overlay Composables
@Composable
fun Dialog(
  visibleKey: String = "",
  modal: Boolean = true,
  backdropBlur: Boolean = true,
  dismissible: Boolean = true,
  modifier: Modifier = Modifier,
  content: DialogNode.() -> Unit = {},
): DialogNode {
  val node = DialogNode(visibleKey, modal, backdropBlur, dismissible, modifier)
  node.content()
  return node
}

@Composable
fun Modal(
  visibleKey: String = "",
  modal: Boolean = true,
  backdropBlur: Boolean = true,
  dismissible: Boolean = true,
  modifier: Modifier = Modifier,
  content: DialogNode.() -> Unit = {},
): DialogNode = Dialog(visibleKey, modal, backdropBlur, dismissible, modifier, content)

@Composable
fun Drawer(
  visibleKey: String = "",
  anchor: String = "left",
  dismissible: Boolean = true,
  modifier: Modifier = Modifier,
  modal: Boolean = true,
  direction: String? = null,
  content: DrawerNode.() -> Unit = {},
): DrawerNode {
  val node = DrawerNode(visibleKey, anchor, dismissible, modifier, modal, direction)
  node.content()
  return node
}

/** A modal sheet anchored to the bottom edge, open while `visibleKey` holds. */
@Composable
fun BottomSheet(
  visibleKey: String = "",
  dismissible: Boolean = true,
  modifier: Modifier = Modifier,
  modal: Boolean = true,
  content: BottomSheetNode.() -> Unit = {},
): BottomSheetNode {
  val node = BottomSheetNode(visibleKey, dismissible, modifier, modal)
  node.content()
  return node
}

@Composable
fun ModalBottomSheet(
  visibleKey: String = "",
  dismissible: Boolean = true,
  modifier: Modifier = Modifier,
  content: BottomSheetNode.() -> Unit = {},
): BottomSheetNode = BottomSheet(visibleKey, dismissible, modifier, true, content)

/** Material 3 `TabRow`: a row of [Tab]s; the panels are the screen's `when (selectedTabIndex)`. */
@Composable
fun TabRow(
  selectedTabIndex: Int,
  modifier: Modifier = Modifier,
  tabs: TabRowNode.() -> Unit = {},
): TabRowNode {
  val node = TabRowNode(selectedTabIndex, modifier)
  node.tabs()
  return node
}

@Composable
fun PrimaryTabRow(
  selectedTabIndex: Int,
  modifier: Modifier = Modifier,
  tabs: TabRowNode.() -> Unit = {},
): TabRowNode = TabRow(selectedTabIndex, modifier, tabs)

@Composable
fun SecondaryTabRow(
  selectedTabIndex: Int,
  modifier: Modifier = Modifier,
  tabs: TabRowNode.() -> Unit = {},
): TabRowNode = TabRow(selectedTabIndex, modifier, tabs)

/** Material 3 `Tab`: `selected`, `onClick`, and its label in `text`. */
@Composable
fun Tab(
  selected: Boolean,
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  text: (TabNode.() -> Unit)? = null,
  content: TabNode.() -> Unit = {},
): TabNode {
  val node = TabNode(selected, null, modifier, enabled)
  (text ?: content).invoke(node)
  return node
}

@Composable
fun SegmentedControl(
  options: List<String> = emptyList(),
  selected: Any = "",
  modifier: Modifier = Modifier,
): SegmentedControlNode = SegmentedControlNode(options, selected, modifier)

@Composable
fun Badge(text: Any, modifier: Modifier = Modifier): TextNode =
  TextNode(text, modifier.className("badge"))

/**
 * Embeds an MCP App (`ui://` resource) as a native `.pb` child slot (`COMPONENT_TYPE_SOLE`) or a
 * sandboxed HTML host frame (`COMPONENT_TYPE_HOST`), lowered at compile time to `<McpApp ... />`.
 */
@Composable
fun McpApp(
  uri: Any,
  id: String? = null,
  server: Any? = null,
  format: Any? = null,
  displayMode: Any? = null,
  input: Any? = null,
  result: Any? = null,
  onToolCall: Any? = null,
  onMessage: Any? = null,
  onContextUpdate: Any? = null,
  onOpenLink: Any? = null,
  onLoad: Any? = null,
  onError: Any? = null,
  modifier: Modifier = Modifier,
): AetherNode {
  val node = AetherNode("McpApp")
  node.applyModifier(modifier)
  return node
}

// =========================================================================
// IDIOMATIC MATERIAL 3, NAVIGATION & DRAWSCOPE STUBS
// =========================================================================

@Composable
fun OutlinedButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Outline, disabled = !enabled, content = content)

@Composable
fun TextButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Ghost, disabled = !enabled, content = content)

@Composable
fun FilledTonalButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(
    onClick,
    modifier,
    variant = ComponentVariant.Secondary,
    disabled = !enabled,
    content = content,
  )

@Composable
fun ElevatedButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(
    onClick,
    modifier,
    variant = ComponentVariant.Secondary,
    disabled = !enabled,
    content = content,
  )

@Composable
fun IconButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Ghost, disabled = !enabled, content = content)

@Composable
fun FloatingActionButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Primary, content = content)

@Composable
fun SmallFloatingActionButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Primary, size = ComponentSize.Small, content = content)

@Composable
fun ExtendedFloatingActionButton(
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  icon: (@Composable () -> Unit)? = null,
  text: (@Composable () -> Unit)? = null,
  content: BoxScope.() -> Unit = {},
): ButtonNode =
  Button(onClick, modifier, variant = ComponentVariant.Primary, content = content)

@Composable
fun ElevatedCard(
  modifier: Modifier = Modifier,
  shape: Shape? = null,
  content: ColumnScope.() -> Unit = {},
): ColumnNode = Column(modifier = modifier, content = content)

@Composable
fun OutlinedCard(
  modifier: Modifier = Modifier,
  shape: Shape? = null,
  content: ColumnScope.() -> Unit = {},
): ColumnNode = Column(modifier = modifier, content = content)

@Composable
fun Surface(
  modifier: Modifier = Modifier,
  shape: Shape? = null,
  color: Color? = null,
  content: BoxScope.() -> Unit = {},
): BoxNode = Box(modifier = modifier, content = content)

@Composable
fun FilterChip(
  selected: Boolean,
  onClick: () -> Unit,
  label: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
): ButtonNode = Button(onClick, modifier, disabled = !enabled) { label() }

@Composable
fun AssistChip(
  onClick: () -> Unit,
  label: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
): ButtonNode = Button(onClick, modifier, disabled = !enabled) { label() }

@Composable
fun InputChip(
  selected: Boolean,
  onClick: () -> Unit,
  label: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
): ButtonNode = Button(onClick, modifier, disabled = !enabled) { label() }

@Composable
fun SuggestionChip(
  onClick: () -> Unit,
  label: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
): ButtonNode = Button(onClick, modifier, disabled = !enabled) { label() }

enum class KeyboardType {
  Text,
  Ascii,
  Number,
  Phone,
  Uri,
  Email,
  Password,
  NumberPassword,
  Decimal,
}

enum class ImeAction {
  Default,
  None,
  Go,
  Search,
  Send,
  Previous,
  Next,
  Done,
}

data class KeyboardOptions(
  val keyboardType: KeyboardType = KeyboardType.Text,
  val imeAction: ImeAction = ImeAction.Default,
)

@Composable
fun TextField(
  value: Any = "",
  onValueChange: (String) -> Unit = {},
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  readOnly: Boolean = false,
  label: (@Composable () -> Unit)? = null,
  placeholder: (@Composable () -> Unit)? = null,
  supportingText: (@Composable () -> Unit)? = null,
  isError: Boolean = false,
  singleLine: Boolean = false,
  maxLines: Int = Int.MAX_VALUE,
  keyboardOptions: KeyboardOptions = KeyboardOptions(),
): InputNode =
  Input(
    value = value,
    modifier = modifier,
    disabled = !enabled,
    multiline = !singleLine,
  )

@Composable
fun OutlinedTextField(
  value: Any = "",
  onValueChange: (String) -> Unit = {},
  modifier: Modifier = Modifier,
  enabled: Boolean = true,
  readOnly: Boolean = false,
  label: (@Composable () -> Unit)? = null,
  placeholder: (@Composable () -> Unit)? = null,
  supportingText: (@Composable () -> Unit)? = null,
  isError: Boolean = false,
  singleLine: Boolean = false,
  maxLines: Int = Int.MAX_VALUE,
  keyboardOptions: KeyboardOptions = KeyboardOptions(),
): InputNode =
  TextField(
    value,
    onValueChange,
    modifier,
    enabled,
    readOnly,
    label,
    placeholder,
    supportingText,
    isError,
    singleLine,
    maxLines,
    keyboardOptions,
  )

@Composable
fun AlertDialog(
  onDismissRequest: () -> Unit,
  confirmButton: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  dismissButton: (@Composable () -> Unit)? = null,
  icon: (@Composable () -> Unit)? = null,
  title: (@Composable () -> Unit)? = null,
  text: (@Composable () -> Unit)? = null,
): DialogNode {
  val node = DialogNode(modifier = modifier)
  title?.invoke()
  text?.invoke()
  confirmButton()
  dismissButton?.invoke()
  return node
}

enum class DrawerValue {
  Closed,
  Open,
}

class DrawerState(var currentValue: DrawerValue = DrawerValue.Closed) {
  val isOpen: Boolean
    get() = currentValue == DrawerValue.Open

  val isClosed: Boolean
    get() = currentValue == DrawerValue.Closed

  suspend fun open() {
    currentValue = DrawerValue.Open
  }

  suspend fun close() {
    currentValue = DrawerValue.Closed
  }
}

fun rememberDrawerState(initialValue: DrawerValue = DrawerValue.Closed): DrawerState =
  DrawerState(initialValue)

@Composable
fun ModalNavigationDrawer(
  drawerContent: @Composable () -> Unit,
  modifier: Modifier = Modifier,
  drawerState: DrawerState = DrawerState(),
  gesturesEnabled: Boolean = true,
  content: @Composable () -> Unit,
): BoxNode {
  val node = BoxNode(modifier)
  drawerContent()
  content()
  return node
}

@Composable
fun ModalDrawerSheet(
  modifier: Modifier = Modifier,
  content: ColumnScope.() -> Unit = {},
): ColumnNode = Column(modifier = modifier, content = content)

@Composable
fun NavigationDrawerItem(
  label: @Composable () -> Unit,
  selected: Boolean,
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  icon: (@Composable () -> Unit)? = null,
): ButtonNode = Button(onClick, modifier) { label() }

class NavBackStackEntry

class NavGraphBuilder {
  fun composable(route: String, content: @Composable (NavBackStackEntry) -> Unit) {}
}

@Composable
fun NavHost(
  navController: NavHostController,
  startDestination: String,
  modifier: Modifier = Modifier,
  builder: NavGraphBuilder.() -> Unit = {},
): BoxNode {
  NavGraphBuilder().builder()
  return BoxNode(modifier)
}

data class Offset(val x: Float = 0f, val y: Float = 0f)

data class Size(val width: Float = 0f, val height: Float = 0f) {
  val minDimension: Float
    get() = minOf(width, height)

  val maxDimension: Float
    get() = maxOf(width, height)
}

data class CornerRadius(val x: Float = 0f, val y: Float = x)

sealed interface DrawStyle

object Fill : DrawStyle

data class Stroke(val width: Float = 0f) : DrawStyle

class Path {
  fun moveTo(x: Float, y: Float) {}

  fun lineTo(x: Float, y: Float) {}

  fun quadraticBezierTo(x1: Float, y1: Float, x2: Float, y2: Float) {}

  fun quadraticTo(x1: Float, y1: Float, x2: Float, y2: Float) {}

  fun cubicTo(x1: Float, y1: Float, x2: Float, y2: Float, x3: Float, y3: Float) {}

  fun close() {}

  fun reset() {}
}

interface DrawScope {
  val size: Size
  val center: Offset

  fun DpValue.toPx(): Float = value.toFloat()

  fun drawLine(
    color: Color,
    start: Offset,
    end: Offset,
    strokeWidth: Float = 0f,
    alpha: Float = 1f,
  ) {}

  fun drawRect(
    color: Color,
    topLeft: Offset = Offset(),
    size: Size = this.size,
    alpha: Float = 1f,
    style: DrawStyle = Fill,
  ) {}

  fun drawRoundRect(
    color: Color,
    topLeft: Offset = Offset(),
    size: Size = this.size,
    cornerRadius: CornerRadius = CornerRadius(),
    style: DrawStyle = Fill,
    alpha: Float = 1f,
  ) {}

  fun drawCircle(
    color: Color,
    radius: Float = size.minDimension / 2f,
    center: Offset = this.center,
    alpha: Float = 1f,
    style: DrawStyle = Fill,
  ) {}

  fun drawOval(
    color: Color,
    topLeft: Offset = Offset(),
    size: Size = this.size,
    alpha: Float = 1f,
    style: DrawStyle = Fill,
  ) {}

  fun drawArc(
    color: Color,
    startAngle: Float,
    sweepAngle: Float,
    useCenter: Boolean,
    topLeft: Offset = Offset(),
    size: Size = this.size,
    alpha: Float = 1f,
    style: DrawStyle = Fill,
  ) {}

  fun drawPath(
    path: Path,
    color: Color,
    alpha: Float = 1f,
    style: DrawStyle = Fill,
  ) {}
}

@Composable
fun Canvas(modifier: Modifier = Modifier, onDraw: DrawScope.() -> Unit): CanvasNode =
  CanvasNode("", modifier)
