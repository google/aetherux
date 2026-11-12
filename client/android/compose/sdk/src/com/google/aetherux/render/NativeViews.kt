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

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.launch

/**
 * Typed props of a native view node (native_views/README.md §6.1).
 *
 * Props are the node's `component_props`. Scalars arrive as their text, and lists and objects as
 * JSON, so every accessor parses on read; a bound (`reactive`) prop is rewritten by the core when
 * its state changes and the view recomposes with the new value.
 */
class NativeViewProps(val raw: Map<String, String>) {
  fun has(name: String): Boolean = raw.containsKey(name)

  fun string(name: String): String? = raw[name]

  fun number(name: String): Double? = raw[name]?.trim()?.toDoubleOrNull()?.takeIf { it.isFinite() }

  fun int(name: String): Int? = number(name)?.toInt()

  fun boolean(name: String): Boolean? =
    when (raw[name]?.trim()?.lowercase()) {
      "true",
      "1" -> true
      "false",
      "0" -> false
      else -> null
    }

  /** A list or object prop as plain Kotlin values (`List`, `Map`, `String`, `Double`, ...). */
  fun json(name: String): Any? = raw[name]?.let { PropJson.parse(it) }

  @Suppress("UNCHECKED_CAST") fun list(name: String): List<Any?>? = json(name) as? List<Any?>

  @Suppress("UNCHECKED_CAST")
  fun obj(name: String): Map<String, Any?>? = json(name) as? Map<String, Any?>
}

/**
 * A small JSON reader for structured props (the SDK carries no JSON library). Returns null for
 * malformed input; numbers are `Double`.
 */
internal object PropJson {
  private const val MAX_DEPTH = 64

  fun parse(text: String): Any? =
    try {
      val r = Reader(text)
      val v = r.value(0)
      r.ws()
      if (r.i != text.length) null else v
    } catch (_: IllegalArgumentException) {
      null
    }

  private class Reader(val s: String) {
    var i = 0

    fun ws() {
      while (i < s.length && s[i].isWhitespace()) i++
    }

    fun fail(): Nothing = throw IllegalArgumentException("bad JSON at $i")

    fun value(depth: Int): Any? {
      if (depth > MAX_DEPTH) fail()
      ws()
      if (i >= s.length) fail()
      return when (val c = s[i]) {
        '{' -> obj(depth)
        '[' -> arr(depth)
        '"' -> str()
        't' -> lit("true", true)
        'f' -> lit("false", false)
        'n' -> lit("null", null)
        else -> if (c == '-' || c.isDigit()) num() else fail()
      }
    }

    fun lit(word: String, v: Any?): Any? {
      if (!s.startsWith(word, i)) fail()
      i += word.length
      return v
    }

    fun num(): Double {
      val start = i
      while (i < s.length && (s[i].isDigit() || s[i] in "+-.eE")) i++
      return s.substring(start, i).toDoubleOrNull() ?: fail()
    }

    fun str(): String {
      i++ // opening quote
      val sb = StringBuilder()
      while (true) {
        if (i >= s.length) fail()
        val c = s[i++]
        when (c) {
          '"' -> return sb.toString()
          '\\' -> {
            if (i >= s.length) fail()
            when (val e = s[i++]) {
              '"',
              '\\',
              '/' -> sb.append(e)
              'b' -> sb.append('\b')
              'f' -> sb.append('\u000C')
              'n' -> sb.append('\n')
              'r' -> sb.append('\r')
              't' -> sb.append('\t')
              'u' -> {
                if (i + 4 > s.length) fail()
                sb.append(s.substring(i, i + 4).toIntOrNull(16)?.toChar() ?: fail())
                i += 4
              }
              else -> fail()
            }
          }
          else -> sb.append(c)
        }
      }
    }

    fun arr(depth: Int): List<Any?> {
      i++
      val out = ArrayList<Any?>()
      ws()
      if (i < s.length && s[i] == ']') {
        i++
        return out
      }
      while (true) {
        out.add(value(depth + 1))
        ws()
        if (i >= s.length) fail()
        when (s[i++]) {
          ',' -> continue
          ']' -> return out
          else -> fail()
        }
      }
    }

    fun obj(depth: Int): Map<String, Any?> {
      i++
      val out = LinkedHashMap<String, Any?>()
      ws()
      if (i < s.length && s[i] == '}') {
        i++
        return out
      }
      while (true) {
        ws()
        if (i >= s.length || s[i] != '"') fail()
        val k = str()
        ws()
        if (i >= s.length || s[i++] != ':') fail()
        out[k] = value(depth + 1)
        ws()
        if (i >= s.length) fail()
        when (s[i++]) {
          ',' -> continue
          '}' -> return out
          else -> fail()
        }
      }
    }
  }
}

/**
 * What a native view package's composable gets (native_views/README.md §6): its typed [props],
 * [dispatch] to run the node's actions with an `$event`, and [Fallback] to render the node's
 * per-instance fallback children (while loading, on error, or when it can't render).
 */
class NativeViewScope
internal constructor(
  val node: UpbNode,
  /** The node's authored id. */
  val nodeId: String,
  val props: NativeViewProps,
  /** Whether the route rendering this view is trusted. */
  val isTrusted: Boolean,
  /**
   * The node's resolved `background-color` (theme tokens and the active color scheme applied), or
   * null when it has none. A view that draws its own surface (a GL / Metal canvas) clears to it, as
   * a transparent web canvas shows the element's background.
   */
  val backgroundColor: androidx.compose.ui.graphics.Color? = null,
  val vp: Long = 0L,
  val viewportState: UiViewportState? = null,
  private val stateWriter: (key: String, value: String) -> Unit = { _, _ -> },
  private val dispatcher: (trigger: String, event: InteractionEvent) -> Unit,
  private val fallback: @Composable (Modifier) -> Unit,
) {
  /** Runs the node's actions for [trigger] with [event] bound as `$event`. */
  fun dispatch(trigger: String, vararg event: Pair<String, Any?>) {
    dispatcher(trigger, InteractionEvent.of(*event))
  }

  /** Whether the node declares an action for [trigger] (`onNextTrack`, `onPreviousTrack`, ...). */
  fun hasAction(trigger: String): Boolean =
    node.findProtoAction(vp, trigger, viewportState = viewportState) != null

  /** Writes a renderer state key (`media.<id>.*`) into the active state store. */
  fun writeState(key: String, value: String) = stateWriter(key, value)

  @Composable fun Fallback(modifier: Modifier = Modifier) = fallback(modifier)
}

/** Registration for native view packages (native_views/README.md §6). */
object NativeViews {
  /**
   * Registers [component] (the manifest's `component`). [allowUntrusted] mirrors the manifest's
   * `security.untrusted_routes`: when false, untrusted routes render the node's fallback instead.
   */
  fun register(
    component: String,
    allowUntrusted: Boolean = false,
    content: @Composable NativeViewScope.(modifier: Modifier) -> Unit,
  ) {
    ComponentRegistry.registerNativeView(component) { node, layoutModifier, context ->
      NativeViewHost(node, layoutModifier, context, allowUntrusted, content)
    }
  }
}

/** Renders a node's children: the per-instance fallback of a native view. */
@Composable
internal fun RenderNativeViewFallback(
  node: UpbNode,
  modifier: Modifier,
  context: ComposeComponentContext,
) {
  val vp = LocalViewportHandle.current
  val fallbackChild = node.children.find { it.nodeTypeVal(vp) == ClientNodeType.FALLBACK }
  if (fallbackChild != null) {
    Box(modifier) {
      RenderComposeNodeSingle(
        node = fallbackChild,
        viewportState = context.viewportState,
        stateStore = context.stateStore,
        modifier = Modifier,
        parent = node,
        layoutCache = context.layoutCache,
        navigationListener = context.navigationListener,
      )
    }
    return
  }
  val children = node.children
  if (children.isEmpty()) {
    Box(modifier)
    return
  }
  Box(modifier) {
    for (child in children) {
      RenderComposeNode(
        node = child,
        viewportState = context.viewportState,
        stateStore = context.stateStore,
        modifier = Modifier,
        layoutCache = context.layoutCache,
        parent = node,
        navigationListener = context.navigationListener,
      )
    }
  }
}

@Composable
private fun NativeViewHost(
  node: UpbNode,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
  allowUntrusted: Boolean,
  content: @Composable NativeViewScope.(modifier: Modifier) -> Unit,
) {
  val vp = LocalViewportHandle.current
  val trusted = context.viewportState.isTrusted
  if (!allowUntrusted && !trusted) {
    RenderNativeViewFallback(node, layoutModifier, context)
    return
  }
  // Read on every composition: a bound prop's change bumps the node and recomposes this.
  val props = NativeViewProps(node.customComponentProps(vp))
  val scope = rememberCoroutineScope()
  val namespace = LocalActiveNamespace.current
  val androidContext = LocalContext.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val nodeScope =
    NativeViewScope(
      node = node,
      nodeId = node.id(vp),
      props = props,
      isTrusted = trusted,
      backgroundColor =
        node.backgroundColorVal(vp, context.viewportState, Theme.colorScheme)?.takeIf {
          it.alpha > 0f
        },
      vp = vp,
      viewportState = context.viewportState,
      stateWriter = { key, value ->
        context.stateStore.setState(key, value)
        onStateChanged?.invoke()
      },
      dispatcher = { trigger, event ->
        val action = node.findProtoAction(vp, trigger, viewportState = context.viewportState)
        if (action != null) {
          val nodeId = node.id(vp)
          scope.launch {
            handleProtoAction(
              action = action,
              stateStore = context.stateStore,
              viewportState = context.viewportState,
              scope = scope,
              navigationListener = context.navigationListener,
              layoutCache = context.layoutCache,
              namespace = namespace,
              context = androidContext,
              onStateChanged = onStateChanged,
              actionKey = "$nodeId:$trigger",
              userInitiated = false,
              event = event,
            )
          }
        }
      },
      fallback = { m -> RenderNativeViewFallback(node, m, context) },
    )
  nodeScope.content(layoutModifier)
}
