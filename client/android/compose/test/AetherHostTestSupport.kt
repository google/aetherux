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

package com.google.aetherux

import android.graphics.Bitmap
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.hasText
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AotEngine
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.InteractionEvent
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.TokenResolver
import com.google.aetherux.render.child
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.id
import com.google.aetherux.render.semanticTypography
import java.io.File
import java.io.FileOutputStream

/**
 * A viewport for host-owned content. Viewports are untrusted by default; most tests here exercise
 * trusted behaviour and opt out explicitly with `isTrusted = false`.
 */
internal fun trustedViewportState() = AetherHostState().apply { isTrusted = true }

// -------------------------------------------------------------------------
// Statically Parsed and Evaluated SDUI Layout Builders
data class TestNode(
  val id: String,
  val nodeType: ClientNodeType,
  val semanticTag: com.google.aetherux.protocol.SemanticTag =
    com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_UNSPECIFIED,
  val classSelectors: List<String> = emptyList(),
  val children: List<TestNode> = emptyList(),
  val actions: Map<String, String> = emptyMap(),
  val isPlaceholder: Boolean = false,
  val typedSvgElement: com.google.aetherux.protocol.SvgElement? = null,
  val typedStateBindings: Map<String, com.google.api.expr.v1alpha1.Expr> = emptyMap(),
  val typedTransientBindings: Map<String, com.google.api.expr.v1alpha1.Expr> = emptyMap(),
  val animation: com.google.aetherux.protocol.AnimationConfig? = null,
  val draggable: Boolean = false,
  val testId: String = "",
  val transientProps: Map<String, String>? = null,
)

/**
 * The typed `UINode` this fixture describes, lowered the way the compiler lowers authored props.
 */
fun TestNode.toUiNode(): com.google.aetherux.protocol.UINode {
  val node =
    com.google.aetherux.protocol.UINode.newBuilder()
      .setId(id)
      .setType(com.google.aetherux.protocol.NodeType.valueOf("NODE_TYPE_${nodeType.name}"))
  if (semanticTag != com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_UNSPECIFIED) {
    node.setSemanticTag(semanticTag)
  }
  node.addAllClassSelectors(classSelectors)
  if (testId.isNotEmpty()) node.setTestId(testId)
  if (draggable) node.setDraggable(true)
  animation?.let { node.setAnimation(it) }
  typedSvgElement?.let { node.setSvgElement(it) }
  TestStyleLowering(node).apply(transientProps.orEmpty())
  for ((trigger, script) in actions) {
    node.addActions(
      com.google.aetherux.protocol.Action.newBuilder().setTrigger(trigger).setScriptPayload(script)
    )
  }
  for ((key, ast) in typedStateBindings) {
    node.addStateBindings(
      com.google.aetherux.protocol.StateBinding.newBuilder().setKey(key).setAst(ast)
    )
  }
  for (child in children) node.addChildren(child.toUiNode())
  return node.build()
}

/** A CEL identifier expression, the AST form of a `{state.key}` binding. */
fun identExpr(name: String): com.google.api.expr.v1alpha1.Expr =
  com.google.api.expr.v1alpha1.Expr.newBuilder()
    .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(name))
    .build()

/** A CEL string constant. */
fun constExpr(value: String): com.google.api.expr.v1alpha1.Expr =
  com.google.api.expr.v1alpha1.Expr.newBuilder()
    .setConstExpr(com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(value))
    .build()

/**
 * `"space-between"` with prefix `CSS_JUSTIFY_CONTENT_` is `CSS_JUSTIFY_CONTENT_SPACE_BETWEEN`. A
 * value that is not a keyword of the enum maps to its 0 (unset) value, which is what the compiler
 * emits for it.
 */
internal inline fun <reified E : Enum<E>> cssEnum(prefix: String, keyword: String): E {
  val name = prefix + keyword.trim().uppercase().replace('-', '_')
  val values = enumValues<E>()
  return values.firstOrNull { it.name == name } ?: values[0]
}

/**
 * Lowers the string props of a [TestNode] onto the typed fields of a `UINode`.
 *
 * The keys are the subset of authored props these fixtures use. Anything not recognised lands in
 * `component_props`, which is where the compiler puts a prop it has no typed field for.
 */
private class TestStyleLowering(private val node: com.google.aetherux.protocol.UINode.Builder) {
  private val style = com.google.aetherux.protocol.LayoutStyle.newBuilder()
  private val text = com.google.aetherux.protocol.TextStyle.newBuilder()
  private val padding = com.google.aetherux.protocol.EdgeInsets.newBuilder()
  private val margin = com.google.aetherux.protocol.EdgeInsets.newBuilder()
  private val border = com.google.aetherux.protocol.BorderSide.newBuilder()
  private var styled = false
  private var hasText = false
  private var hasPadding = false
  private var hasMargin = false
  private var hasBorder = false

  fun apply(props: Map<String, String>) {
    for ((key, value) in props) lower(key, value)
    if (hasText) style.setTextStyle(text).also { styled = true }
    if (hasPadding) style.setPadding(padding).also { styled = true }
    if (hasMargin) style.setMargin(margin).also { styled = true }
    if (hasBorder) style.setBorder(border).also { styled = true }
    if (styled) node.setLayoutStyle(style)
  }

  private fun lower(key: String, value: String) {
    when (key) {
      "value" -> node.setTextValue(value)
      "src" -> node.setUrl(value)
      "ve" -> node.setTrackingId(value)
      "testId" -> node.setTestId(value)
      "a11y_label" -> node.setA11YLabel(value)
      "a11yIsContainer" -> node.setA11YIsContainer(value == "true")
      "resizeMode" -> node.setImageAspectScale(value).setMediaObjectFit(value)
      "onTap" ->
        node.addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onTap")
            .setScriptPayload(value)
        )
      "width" -> style.setWidth(dimension(value)).also { styled = true }
      "height" -> style.setHeight(dimension(value)).also { styled = true }
      "minHeight" -> style.setMinHeight(dimension(value)).also { styled = true }
      "gap" -> style.setGap(dimension(value)).also { styled = true }
      "direction" ->
        style
          .setDirection(
            cssEnum<com.google.aetherux.protocol.StackDirection>("STACK_DIRECTION_", value)
          )
          .also { styled = true }
      "alignItems" ->
        style
          .setAlignItems(cssEnum<com.google.aetherux.protocol.CssAlign>("CSS_ALIGN_", value))
          .also { styled = true }
      "justifyContent" ->
        style
          .setJustifyContent(
            cssEnum<com.google.aetherux.protocol.CssJustifyContent>("CSS_JUSTIFY_CONTENT_", value)
          )
          .also { styled = true }
      "background" -> argb(value)?.let { style.setBackgroundColor(it).also { styled = true } }
      "borderRadius" -> {
        val d = dimension(value)
        style.setRadius(
          com.google.aetherux.protocol.BorderRadiusInfo.newBuilder()
            .setTopLeft(d)
            .setTopRight(d)
            .setBottomLeft(d)
            .setBottomRight(d)
        )
        styled = true
      }
      "padding" -> insets(padding, value, value, value, value).also { hasPadding = true }
      "paddingHorizontal" -> insets(padding, left = value, right = value).also { hasPadding = true }
      "paddingVertical" -> insets(padding, top = value, bottom = value).also { hasPadding = true }
      "paddingStart" -> insets(padding, left = value).also { hasPadding = true }
      "paddingEnd" -> insets(padding, right = value).also { hasPadding = true }
      "margin" -> insets(margin, value, value, value, value).also { hasMargin = true }
      "marginEnd" -> insets(margin, right = value).also { hasMargin = true }
      "color" -> argb(value)?.let { text.setColor(it).also { hasText = true } }
      "fontSize" -> text.setFontSize(dimension(value)).also { hasText = true }
      "fontWeight" -> text.setFontWeight(fontWeight(value)).also { hasText = true }
      "maxLines" -> text.setMaxLines(value.trimEnd('u').toInt()).also { hasText = true }
      "borderWidth" -> border.setWidth(dimension(value).dp).also { hasBorder = true }
      "borderColor" -> argb(value)?.let { border.setColor(it).also { hasBorder = true } }
      "border" -> {
        // `<width> <style> <color>` shorthand.
        val parts = value.split(' ').filter { it.isNotEmpty() }
        parts.getOrNull(0)?.let { border.setWidth(dimension(it).dp) }
        parts.getOrNull(1)?.let {
          border.setStyle(
            com.google.aetherux.protocol.BorderStyle.valueOf("BORDER_STYLE_${it.uppercase()}")
          )
        }
        parts.getOrNull(2)?.let { c -> argb(c)?.let { border.setColor(it) } }
        hasBorder = true
      }
      else ->
        node.putComponentProps(
          key,
          com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(value).build(),
        )
    }
  }

  private fun insets(
    b: com.google.aetherux.protocol.EdgeInsets.Builder,
    top: String? = null,
    bottom: String? = null,
    left: String? = null,
    right: String? = null,
  ) {
    top?.let { b.setTop(dimension(it)) }
    bottom?.let { b.setBottom(dimension(it)) }
    left?.let { b.setLeft(dimension(it)) }
    right?.let { b.setRight(dimension(it)) }
  }

  private fun dimension(raw: String): com.google.aetherux.protocol.DimensionValue {
    val v = raw.trim().removeSuffix("u")
    val b = com.google.aetherux.protocol.DimensionValue.newBuilder()
    return if (v.endsWith("%")) {
      b.setPercentage(v.dropLast(1).toFloat() / 100f).build()
    } else {
      b.setDp(v.removeSuffix("px").removeSuffix("dp").toFloat()).build()
    }
  }

  /** `#rgb`, `#rrggbb`, `#aarrggbb` or `0xaarrggbb[u]` as an ARGB colour; null otherwise. */
  private fun argb(raw: String): com.google.aetherux.protocol.ColorValue? {
    val v = raw.trim()
    val hex =
      when {
        v.startsWith("#") -> v.substring(1)
        v.startsWith("0x") -> v.substring(2).removeSuffix("u")
        else -> return null
      }
    val digits =
      when (hex.length) {
        3 -> hex.map { "$it$it" }.joinToString("")
        6,
        8 -> hex
        else -> return null
      }
    val value = digits.toLong(16)
    val withAlpha = if (digits.length == 6) 0xFF000000L or value else value
    return com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(withAlpha.toInt()).build()
  }

  private fun fontWeight(raw: String): Int =
    when (raw.lowercase()) {
      "thin" -> 100
      "light" -> 300
      "normal",
      "regular" -> 400
      "medium" -> 500
      "semibold" -> 600
      "bold" -> 700
      "black" -> 900
      else -> raw.toIntOrNull() ?: 400
    }
}

/**
 * Mounts [node] under [parentId] (the root when empty) through the typed `TreePatches` path a
 * server patch takes. The whole subtree goes in one insert, so a fixture is one round trip
 * regardless of its depth.
 */
fun insertTestNodeIntoRustCore(viewportState: AetherHostState, parentId: String, node: TestNode) {
  viewportState.applyTreePatches(
    treeInsert(parentId, TestLinker.linkedNode(node.toUiNode())).toByteArray()
  )
}

fun handleProtoAction(
  action: com.google.aetherux.protocol.Action,
  stateStore: StateStore,
  viewportState: AetherHostState? = null,
  scope: kotlinx.coroutines.CoroutineScope,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  namespace: String? = null,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  currentPath: String? = null,
  actionKey: String? = null,
  event: InteractionEvent? = null,
) {
  com.google.aetherux.render.handleProtoAction(
    action = com.google.aetherux.render.ClientAction.parseFrom(action.toByteArray()),
    stateStore = stateStore,
    viewportState = viewportState,
    scope = scope,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    namespace = namespace ?: "",
    context = context,
    onStateChanged = onStateChanged,
    engine = engine,
    currentPath = currentPath,
    actionKey = actionKey,
    event = event,
  )
}

fun handleProtoCommand(
  cmd: com.google.aetherux.protocol.Command,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  namespace: String? = null,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  viewportState: AetherHostState? = null,
  engine: AotEngine? = null,
  currentPath: String? = null,
  depth: Int = 0,
) {
  com.google.aetherux.render.handleProtoCommand(
    cmd = com.google.aetherux.render.ClientCommand.parseFrom(cmd.toByteArray()),
    stateStore = stateStore,
    scope = scope,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    namespace = namespace ?: "",
    context = context,
    onStateChanged = onStateChanged,
    viewportState = viewportState,
    engine = engine,
    currentPath = currentPath,
    depth = depth,
  )
}

fun dispatchNativePluginCall(
  call: com.google.aetherux.render.ClientPluginCall,
  engine: AotEngine,
  viewportState: AetherHostState? = null,
  scope: kotlinx.coroutines.CoroutineScope,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  stateStore: StateStore,
) {
  com.google.aetherux.render.dispatchNativePluginCall(
    call = call,
    engine = engine,
    viewportState = viewportState,
    scope = scope,
    context = context,
    onStateChanged = onStateChanged,
    stateStore = stateStore,
  )
}

fun dispatchNativePluginCall(
  call: com.google.aetherux.protocol.PluginCall,
  engine: AotEngine,
  viewportState: AetherHostState? = null,
  scope: kotlinx.coroutines.CoroutineScope,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  stateStore: StateStore,
) {
  com.google.aetherux.render.dispatchNativePluginCall(
    call = com.google.aetherux.render.ClientPluginCall.parseFrom(call.toByteArray()),
    engine = engine,
    viewportState = viewportState,
    scope = scope,
    context = context,
    onStateChanged = onStateChanged,
    stateStore = stateStore,
  )
}

fun TokenResolver.loadBundle(tokens: com.google.aetherux.protocol.DesignTokens) {
  loadBundle(tokens.toByteArray())
}

fun TokenResolver.resolveColor(
  colorVal: com.google.aetherux.protocol.ColorValue,
  fallback: androidx.compose.ui.graphics.Color = androidx.compose.ui.graphics.Color.Unspecified,
  isDark: Boolean = false,
): androidx.compose.ui.graphics.Color {
  val fb = if (colorVal.hasArgb()) androidx.compose.ui.graphics.Color(colorVal.argb) else fallback
  if (colorVal.tokenKey.isNotEmpty()) {
    return resolveColor(colorVal.tokenKey, fb, isDark)
  }
  return fb
}

fun TokenResolver.resolveDimension(
  dim: com.google.aetherux.protocol.DimensionValue,
  fallback: androidx.compose.ui.unit.Dp = 0.dp,
): androidx.compose.ui.unit.Dp {
  val fb = if (dim.hasDp()) dim.dp.dp else fallback
  if (dim.tokenKey.isNotEmpty()) {
    return resolveDimension(dim.tokenKey, fb)
  }
  return fb
}

fun semanticTypography(tag: com.google.aetherux.protocol.SemanticTag) =
  com.google.aetherux.render.semanticTypography(
    com.google.aetherux.render.SemanticTag.forNumber(tag.number)
      ?: com.google.aetherux.render.SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  )

/** A single-op `TreePatches` that appends [node] under [parentId]. */
fun treeInsert(
  parentId: String,
  node: com.google.aetherux.protocol.UINode,
): com.google.aetherux.protocol.TreePatches =
  com.google.aetherux.protocol.TreePatches.newBuilder()
    .addPatches(
      com.google.aetherux.protocol.TreePatch.newBuilder()
        .setInsert(
          com.google.aetherux.protocol.InsertNode.newBuilder()
            .setParentId(parentId)
            .setIndex(-1)
            .setNode(node)
        )
    )
    .build()

@androidx.compose.runtime.Composable
fun com.google.aetherux.render.RenderingContext.RenderTestNode(
  testNode: TestNode,
  modifier: Modifier,
) {
  val subVp =
    androidx.compose.runtime.remember(testNode) {
      trustedViewportState().also { insertTestNodeIntoRustCore(it, "", testNode) }
    }
  androidx.compose.runtime.DisposableEffect(subVp) { onDispose { subVp.close() } }
  val root = com.google.aetherux.render.upbRoot(subVp.getRawHandleOrZero())
  if (root.isValid) {
    androidx.compose.runtime.CompositionLocalProvider(
      com.google.aetherux.render.LocalViewportState provides subVp,
      com.google.aetherux.render.LocalViewportHandle provides subVp.getRawHandleOrZero(),
    ) {
      RenderComposeNode(
        node = root,
        viewportState = subVp,
        stateStore = stateStore,
        modifier = modifier,
      )
    }
  }
}

fun create_gm_chip_test_node(): TestNode {
  return TestNode(
    id = "stack_0",
    nodeType = ClientNodeType.STACK,
    transientProps =
      mapOf(
        "direction" to "horizontal",
        "alignItems" to "ALIGN_ITEMS_CENTER",
        "justifyContent" to "JUSTIFY_CONTENT_CENTER",
        "height" to "40",
        "marginEnd" to "8",
        "borderColor" to "#e2e8f0",
        "borderRadius" to "20",
        "borderWidth" to "1",
        "a11yIsContainer" to "true",
        "a11y_label" to "Placeholder-chip-title",
        "a11y_traits" to "{'type': 'ArrayLiteral', 'elements': ['ACCESSIBILITY_TRAIT_BUTTON']}",
      ),
    children =
      listOf(
        TestNode(
          id = "stack_0",
          nodeType = ClientNodeType.STACK,
          transientProps =
            mapOf(
              "direction" to "horizontal",
              "alignItems" to "ALIGN_ITEMS_CENTER",
              "height" to "40",
              "justifyContent" to "JUSTIFY_CONTENT_CENTER",
              "paddingStart" to "10",
              "paddingEnd" to "16",
            ),
          children =
            listOf(
              TestNode(
                id = "stack_0",
                nodeType = ClientNodeType.STACK,
                transientProps = mapOf("direction" to "vertical", "paddingEnd" to "8"),
                children =
                  listOf(
                    TestNode(
                      id = "image_0",
                      nodeType = ClientNodeType.IMAGE,
                      transientProps =
                        mapOf(
                          "height" to "24",
                          "width" to "24",
                          "src" to
                            "https://www.gstatic.com/images/icons/material/system_gm/2x/public_grey600_24dp.png",
                          "borderRadius" to "0",
                        ),
                      children = emptyList(),
                      actions = emptyMap(),
                      typedStateBindings = emptyMap(),
                    )
                  ),
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              ),
              TestNode(
                id = "stack_1",
                nodeType = ClientNodeType.STACK,
                transientProps = mapOf("direction" to "vertical"),
                children =
                  listOf(
                    TestNode(
                      id = "text_0",
                      nodeType = ClientNodeType.TEXT,
                      transientProps =
                        mapOf(
                          "color" to "#0f172a",
                          "font-name" to "google-sans-medium",
                          "fontSize" to "14",
                          "maxLines" to "1u",
                          "value" to "Placeholder-chip-title",
                          "text-line-spacing" to "2",
                        ),
                      children = emptyList(),
                      actions = emptyMap(),
                      typedStateBindings = emptyMap(),
                    )
                  ),
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              ),
            ),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        )
      ),
    actions = emptyMap(),
    typedStateBindings = emptyMap(),
  )
}

fun create_info_card_test_node(): TestNode {
  return TestNode(
    id = "stack_0",
    nodeType = ClientNodeType.STACK,
    transientProps =
      mapOf(
        "direction" to "horizontal",
        "borderRadius" to "8",
        "shadow_radius" to "8",
        "background" to "0xffffffffu",
        "padding" to "12",
        "margin" to "12",
      ),
    children =
      listOf(
        TestNode(
          id = "image_0",
          nodeType = ClientNodeType.IMAGE,
          transientProps =
            mapOf(
              "width" to "30",
              "width-unit" to "percent",
              "minHeight" to "24",
              "borderRadius" to "8",
              "src" to "http://www.gstatic.com/discover/onboarding/Pets.png",
              "image-source-width" to "384",
              "image-source-height" to "384",
              "resizeMode" to "CONTENT_MODE_SCALE_ASPECT_FIT",
              "marginEnd" to "12",
            ),
          children = emptyList(),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        TestNode(
          id = "text_1",
          nodeType = ClientNodeType.TEXT,
          transientProps =
            mapOf(
              "width" to "70",
              "width-unit" to "percent",
              "value" to
                "The Labrador Retriever, or just Labrador, is one of the most popular breeds of dog in Canada, the United Kingdom and the United States.",
              "fontSize" to "14",
            ),
          children = emptyList(),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
      ),
    actions = emptyMap(),
    typedStateBindings = emptyMap(),
  )
}

fun create_clickable_hello_world_test_node(): TestNode {
  return TestNode(
    id = "stack_0",
    nodeType = ClientNodeType.STACK,
    transientProps =
      mapOf(
        "direction" to "vertical",
        "onTap" to
          "{'set_entity_command': {'identifier': {'is_toggled': False}, 'entity': \"{'is_toggled': True}\"}}",
      ),
    children =
      listOf(
        TestNode(
          id = "text_0",
          nodeType = ClientNodeType.TEXT,
          transientProps = mapOf("value" to "tap to reveal a secret text!", "fontSize" to "30"),
          children = emptyList(),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        )
      ),
    actions = emptyMap(),
    typedStateBindings = emptyMap(),
  )
}

fun saveBitmapAsBmp(bitmap: Bitmap, file: File) {
  val width = bitmap.width
  val height = bitmap.height
  val pad = (4 - (width * 3) % 4) % 4
  val pixelDataSize = (width * 3 + pad) * height
  val fileSize = 54 + pixelDataSize

  val header = ByteArray(54)
  header[0] = 'B'.code.toByte()
  header[1] = 'M'.code.toByte()
  header[2] = (fileSize and 0xFF).toByte()
  header[3] = ((fileSize shr 8) and 0xFF).toByte()
  header[4] = ((fileSize shr 16) and 0xFF).toByte()
  header[5] = ((fileSize shr 24) and 0xFF).toByte()
  header[10] = 54
  header[14] = 40
  header[18] = (width and 0xFF).toByte()
  header[19] = ((width shr 8) and 0xFF).toByte()
  header[20] = ((width shr 16) and 0xFF).toByte()
  header[21] = ((width shr 24) and 0xFF).toByte()
  header[22] = (height and 0xFF).toByte()
  header[23] = ((height shr 8) and 0xFF).toByte()
  header[24] = ((height shr 16) and 0xFF).toByte()
  header[25] = ((height shr 24) and 0xFF).toByte()
  header[26] = 1
  header[28] = 24
  header[34] = (pixelDataSize and 0xFF).toByte()
  header[35] = ((pixelDataSize shr 8) and 0xFF).toByte()
  header[36] = ((pixelDataSize shr 16) and 0xFF).toByte()
  header[37] = ((pixelDataSize shr 24) and 0xFF).toByte()

  java.io.BufferedOutputStream(FileOutputStream(file)).use { out ->
    out.write(header)
    for (y in height - 1 downTo 0) {
      for (x in 0 until width) {
        val color = bitmap.getPixel(x, y)
        val r = ((color shr 16) and 0xFF).toByte()
        val g = ((color shr 8) and 0xFF).toByte()
        val b = (color and 0xFF).toByte()
        out.write(byteArrayOf(b, g, r))
      }
      if (pad > 0) {
        out.write(ByteArray(pad))
      }
    }
  }
}
