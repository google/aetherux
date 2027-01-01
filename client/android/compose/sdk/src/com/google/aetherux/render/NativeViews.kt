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
import androidx.compose.foundation.layout.Column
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
 * Capability-based security policy for a registered native view component (native_views/README.md
 * §6).
 */
data class NativeViewPolicy(
  val declaredCapabilities: Set<String> = emptySet(),
  val untrustedAllow: Set<String> = emptySet(),
  val untrustedBlocked: Boolean = true,
  val networkSchemes: Set<String> = setOf("https"),
  val untrustedOrigins: Set<String>? = null,
  val gatedProps: Map<String, Set<String>> = emptyMap(),
  val gatedEvents: Map<String, Set<String>> = emptyMap(),
) {
  companion object {
    val ALLOW_UNTRUSTED = NativeViewPolicy(untrustedBlocked = false)
    val BLOCK_UNTRUSTED = NativeViewPolicy(untrustedBlocked = true)

    private val NON_NETWORK_SCHEMES =
      setOf("data", "blob", "asset", "file", "content", "android.resource")

    internal fun normalizePropKey(raw: String): String {
      val trimmed = raw.trim()
      val withoutData =
        if (trimmed.length >= 5 && trimmed.substring(0, 5).equals("data-", ignoreCase = true)) {
          trimmed.substring(5)
        } else {
          trimmed
        }
      return buildString(withoutData.length) {
        for (ch in withoutData) {
          if (ch != '-' && ch != '_') append(ch.lowercaseChar())
        }
      }
    }

    internal fun normalizeEventKey(raw: String): String {
      val trimmed = raw.trim()
      val withoutAe =
        if (trimmed.length >= 3 && trimmed.substring(0, 3).equals("ae-", ignoreCase = true)) {
          trimmed.substring(3)
        } else {
          trimmed
        }
      return buildString(withoutAe.length) {
        for (ch in withoutAe) {
          if (ch != '-' && ch != '_') append(ch.lowercaseChar())
        }
      }
    }

    internal fun isReservedCapabilityAttr(raw: String): Boolean {
      val norm = normalizePropKey(raw)
      return norm == "capabilities" || norm == "aecapabilities" || norm == "allowclientscripts"
    }

    internal fun isNetworkOrExternalUrl(rawUrl: String): Boolean {
      val trimmed = rawUrl.trim()
      if (trimmed.isEmpty()) return false
      if (trimmed.startsWith("//")) return true
      val beforeSlash = trimmed.substringBefore('/').substringBefore('?').substringBefore('#')
      val colon = beforeSlash.indexOf(':')
      if (colon <= 0) return false
      val scheme = beforeSlash.substring(0, colon).lowercase()
      if (scheme.any { !it.isLetterOrDigit() && it != '+' && it != '-' && it != '.' }) return false
      return scheme !in NON_NETWORK_SCHEMES
    }

    internal fun normalizeOrigin(rawUrl: String): String? {
      return try {
        val uri = java.net.URI(rawUrl.trim())
        val scheme = uri.scheme?.lowercase() ?: return null
        val host = uri.host?.lowercase() ?: return null
        val port = uri.port
        val isDefault =
          ((scheme == "https" || scheme == "wss") && port == 443) ||
            ((scheme == "http" || scheme == "ws") && port == 80)
        val portSuffix = if (port > 0 && !isDefault) ":$port" else ""
        "$scheme://$host$portSuffix"
      } catch (_: Exception) {
        null
      }
    }
  }
}

/**
 * What a native view package's composable gets (native_views/README.md §6): its typed [props],
 * [dispatch] to run the node's actions with an `$event`, [capabilities] granted on this route, and
 * [Fallback] to render the node's per-instance fallback (its `fallback` prop).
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
  val viewportState: AetherHostState? = null,
  /** The [StateStore] owning the surface rendering this native view, or null when unbound. */
  val stateStore: StateStore? = null,
  /** Whether the owning surface is an untrusted/sandboxed MCP App guest. */
  val isMcpGuest: Boolean = false,
  /** Whether this native view carries authored children (excluding `FALLBACK`; Contract 4). */
  val hasChildren: Boolean = false,
  internal val policy: NativeViewPolicy =
    if (isTrusted) NativeViewPolicy.ALLOW_UNTRUSTED else NativeViewPolicy.BLOCK_UNTRUSTED,
  private val stateWriter: (key: String, value: String) -> Unit = { _, _ -> },
  private val dispatcher: (trigger: String, event: InteractionEvent) -> Unit,
  private val fallback: @Composable (Modifier) -> Unit,
  private val childrenContent: @Composable (Modifier) -> Unit = { Box(it) },
) {
  /** Capabilities granted to this view instance on the active route. */
  val capabilities: Set<String>
    get() =
      when {
        isTrusted -> policy.declaredCapabilities
        policy.untrustedBlocked -> emptySet()
        else -> policy.untrustedAllow
      }

  /** Outbound network schemes permitted when `network` capability is granted. */
  val networkSchemes: Set<String>
    get() = policy.networkSchemes

  /** Concrete origin allowlist on untrusted routes (`null` when unrestricted). */
  val networkOrigins: Set<String>?
    get() = if (isTrusted) null else policy.untrustedOrigins

  /** Whether [name] is granted for this view instance on the active route. */
  fun hasCapability(name: String): Boolean {
    if (policy.declaredCapabilities.isEmpty()) {
      return isTrusted || !policy.untrustedBlocked
    }
    return if (isTrusted) {
      name in policy.declaredCapabilities
    } else {
      !policy.untrustedBlocked && name in policy.untrustedAllow
    }
  }

  /**
   * Checks whether [rawUrl] is permitted for outbound loading. Bundled local paths (`/...`) and
   * `data:`/`asset:`/`file:` URLs are always allowed; remote URLs on untrusted routes require the
   * `network` capability plus matching scheme and (when configured) origin allowlist.
   */
  fun isNetworkUrlAllowed(rawUrl: String): Boolean {
    val trimmed = rawUrl.trim()
    if (trimmed.isEmpty()) return false
    if (!NativeViewPolicy.isNetworkOrExternalUrl(trimmed)) return true
    if (isTrusted) return true
    if (!hasCapability("network")) return false
    val origin = NativeViewPolicy.normalizeOrigin(trimmed) ?: return false
    val scheme = origin.substringBefore("://")
    if (scheme !in policy.networkSchemes.map { it.lowercase() }) return false
    val allowedOrigins =
      policy.untrustedOrigins
        ?.takeIf { it.isNotEmpty() }
        ?.mapNotNullTo(HashSet()) { NativeViewPolicy.normalizeOrigin(it) }
    return allowedOrigins == null || origin in allowedOrigins
  }

  /**
   * Formats the active capability grant in the cross-platform space-separated token syntax
   * (`"all"`, `"none"`, or `"network:https,wss@https://... scripts"`).
   */
  fun capabilitySpec(): String {
    if (isTrusted || (policy.declaredCapabilities.isEmpty() && !policy.untrustedBlocked)) {
      return "all"
    }
    val granted = capabilities
    if (policy.untrustedBlocked || granted.isEmpty()) return "none"
    return granted
      .sorted()
      .map { cap ->
        if (cap == "network") {
          val schemes = policy.networkSchemes.ifEmpty { setOf("https") }.sorted().joinToString(",")
          val origins = policy.untrustedOrigins?.filter { it.isNotBlank() }.orEmpty()
          if (origins.isEmpty()) "network:$schemes"
          else "network:$schemes@${origins.joinToString(",")}"
        } else {
          cap
        }
      }
      .joinToString(" ")
  }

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

  /**
   * Renders authored child Aether nodes (excluding `FALLBACK`) for container native views
   * declaring `"children": true` (Contract 4).
   */
  @Composable fun Children(modifier: Modifier = Modifier) = childrenContent(modifier)
}

/** Registration for native view packages (native_views/README.md §6). */
object NativeViews {
  private val configuredPolicies =
    java.util.concurrent.ConcurrentHashMap<String, NativeViewPolicy>()

  /**
   * Applies an application-level [NativeViewPolicy] override (generated from
   * `aether_app_config.json` `native_views` into `NativeViewsRegistry`).
   */
  fun configurePolicy(component: String, policy: NativeViewPolicy) {
    configuredPolicies[component] = policy
  }

  /** Clears application-level policy overrides (for test isolation). */
  fun clearConfiguredPolicies() {
    configuredPolicies.clear()
  }

  internal fun resolveEffectivePolicy(
    component: String,
    registered: NativeViewPolicy,
  ): NativeViewPolicy {
    val configured = configuredPolicies[component] ?: return registered
    return configured.copy(
      gatedProps = configured.gatedProps.ifEmpty { registered.gatedProps },
      gatedEvents = configured.gatedEvents.ifEmpty { registered.gatedEvents },
    )
  }

  /** Registers [component] with an explicit [NativeViewPolicy]. */
  fun register(
    component: String,
    policy: NativeViewPolicy,
    content: @Composable NativeViewScope.(modifier: Modifier) -> Unit,
  ) {
    ComponentRegistry.registerNativeView(component) { node, layoutModifier, context ->
      NativeViewHost(node, layoutModifier, context, component, policy, content)
    }
  }

  /**
   * Registers [component] (the manifest's `component`). [allowUntrusted] mirrors legacy
   * `security.untrusted_routes`: when false, untrusted routes render the node's fallback instead.
   */
  fun register(
    component: String,
    allowUntrusted: Boolean = false,
    content: @Composable NativeViewScope.(modifier: Modifier) -> Unit,
  ) {
    register(
      component = component,
      policy =
        if (allowUntrusted) NativeViewPolicy.ALLOW_UNTRUSTED else NativeViewPolicy.BLOCK_UNTRUSTED,
      content = content,
    )
  }
}

/**
 * Renders a native view's per-instance fallback: its `FALLBACK` child, authored as `fallback`
 * (native view contract 3). A native view has no other children; without a fallback this is an
 * empty box at the node's layout.
 */
@Composable
internal fun RenderNativeViewFallback(
  node: UpbNode,
  modifier: Modifier,
  context: ComposeComponentContext,
) {
  val vp = LocalViewportHandle.current
  val fallbackChild = node.children.find { it.nodeTypeVal(vp) == ClientNodeType.FALLBACK }
  if (fallbackChild == null) {
    Box(modifier)
    return
  }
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
}

@Composable
internal fun RenderNativeViewChildren(
  node: UpbNode,
  modifier: Modifier,
  context: ComposeComponentContext,
) {
  val vp = LocalViewportHandle.current
  val contentChildren = node.children.filter { it.nodeTypeVal(vp) != ClientNodeType.FALLBACK }
  if (contentChildren.isEmpty()) {
    Box(modifier)
    return
  }
  Column(modifier) {
    for (child in contentChildren) {
      RenderComposeNodeSingle(
        node = child,
        viewportState = context.viewportState,
        stateStore = context.stateStore,
        modifier = Modifier,
        parent = node,
        layoutCache = context.layoutCache,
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
  component: String,
  registeredPolicy: NativeViewPolicy,
  content: @Composable NativeViewScope.(modifier: Modifier) -> Unit,
) {
  val vp = LocalViewportHandle.current
  val trusted = context.viewportState.isTrusted
  val effectivePolicy = NativeViews.resolveEffectivePolicy(component, registeredPolicy)
  if (!trusted && effectivePolicy.untrustedBlocked) {
    RenderNativeViewFallback(node, layoutModifier, context)
    return
  }
  // Read on every composition: a bound prop's change bumps the node and recomposes this.
  val rawProps = node.customComponentProps(vp)
  val filteredProps =
    if (trusted) {
      rawProps.filterKeys { !NativeViewPolicy.isReservedCapabilityAttr(it) }
    } else {
      val normalizedGates = HashMap<String, MutableSet<String>>()
      for ((k, caps) in effectivePolicy.gatedProps) {
        normalizedGates.getOrPut(NativeViewPolicy.normalizePropKey(k)) { HashSet() }.addAll(caps)
      }
      rawProps.filterKeys { key ->
        if (NativeViewPolicy.isReservedCapabilityAttr(key)) return@filterKeys false
        val required = normalizedGates[NativeViewPolicy.normalizePropKey(key)]
        required == null || effectivePolicy.untrustedAllow.containsAll(required)
      }
    }
  val props = NativeViewProps(filteredProps)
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
      stateStore = context.stateStore,
      isMcpGuest = McpAppGuestRegistry.isGuest(context.stateStore),
      hasChildren = node.children.any { it.nodeTypeVal(vp) != ClientNodeType.FALLBACK },
      policy = effectivePolicy,
      stateWriter = { key, value ->
        context.stateStore.setState(key, value)
        onStateChanged?.invoke()
      },
      dispatcher = { trigger, event ->
        if (!trusted && effectivePolicy.gatedEvents.isNotEmpty()) {
          val normTrigger = NativeViewPolicy.normalizeEventKey(trigger)
          val blocked =
            effectivePolicy.gatedEvents.any { (gatedKey, reqCaps) ->
              NativeViewPolicy.normalizeEventKey(gatedKey) == normTrigger &&
                !effectivePolicy.untrustedAllow.containsAll(reqCaps)
            }
          if (blocked) return@NativeViewScope
        }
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
      childrenContent = { m -> RenderNativeViewChildren(node, m, context) },
    )
  nodeScope.content(
    layoutModifier.aetherEmbeddedView(context.viewportState.backdropBlurScope)
  )
}
