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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.render

import androidx.annotation.Keep
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

/**
 * The array handed across the boundary when a map is empty.
 *
 * An empty `Array<String>` is immutable in practice -- there is nothing in it to mutate -- so every
 * empty map can share one instead of allocating a zero-length array that the native side will
 * immediately read a length of 0 from and discard.
 */
private val EMPTY_STRING_ARRAY = emptyArray<String>()

/** The result of a data update that changed no node. */
private val EMPTY_LONG_ARRAY = LongArray(0)

/** Default blocked host routes for untrusted viewports. */
private val DEFAULT_BLOCKED_HOST_ROUTES = listOf("/settings*", "/admin*", "/account*", "/debug*")

/**
 * Flattens a map into the `[k0, v0, k1, v1, ...]` array [applyDataUpdate]'s native expects: one
 * allocation, exactly sized.
 *
 * The unchecked cast is sound because the loop writes every slot before it: the array is `size * 2`
 * long and each entry contributes exactly two slots.
 */
private fun flattenToKeyValueArray(map: Map<String, String>): Array<String> {
  if (map.isEmpty()) return EMPTY_STRING_ARRAY
  val flat = arrayOfNulls<String>(map.size * 2)
  var i = 0
  for ((k, v) in map) {
    flat[i++] = k
    flat[i++] = v
  }
  @Suppress("UNCHECKED_CAST")
  return flat as Array<String>
}

internal class AnnotatedTextCacheEntry(
  @JvmField val handle: Long,
  @JvmField val textTransformCode: Int,
  @JvmField val rawLabel: String,
  @JvmField val transformedLabel: String,
  @JvmField val annotated: androidx.compose.ui.text.AnnotatedString?,
)

/**
 * Hook installed by [FlatScreenView] so state updates on a flat-screen-bound viewport run their
 * native state write, CEL AST evaluation, and repeater reconciliation off the UI thread immediately
 * before building the updated [FlatScene].
 */
internal interface FlatScreenUpdateSink {
  val isExecutingBgBatch: Boolean
  val bgScratchBuf: LongArray

  fun onStateFloat(key: String, value: Double): Boolean

  fun onStateBoolean(key: String, value: Boolean): Boolean

  fun onStateString(key: String, value: String): Boolean

  fun onDataUpdatePairs(pairs: Array<String>, copyPairs: Boolean): Boolean

  fun onChangedKeys(keys: Array<String>): Boolean

  fun onStateMutation(expectLargeBuild: Boolean, mutation: (AetherHostState) -> LongArray): Boolean
}

private val WEB_SCHEMES = setOf("http", "https")

private object GlobRegexCache {
  private const val MAX_ENTRIES = 256
  private val lock = Any()
  private val cache = HashMap<String, Regex>()

  fun matches(glob: String, text: String): Boolean {
    if (!glob.contains("*")) return glob == text
    val regex =
      synchronized(lock) {
        cache[glob]
          ?: run {
            val pattern = "^" + glob.split("*").joinToString(".*") { Regex.escape(it) } + "$"
            val compiled = Regex(pattern)
            if (cache.size >= MAX_ENTRIES) cache.clear()
            cache[glob] = compiled
            compiled
          }
      }
    return regex.matches(text)
  }
}

private data class NormalizedRoute(
  val scheme: String?,
  val host: String?,
  val port: Int?,
  val path: String,
  val isMalformed: Boolean,
) {
  val effectivePort: Int?
    get() = port ?: defaultPort(scheme)

  fun hasSameOrigin(other: NormalizedRoute): Boolean {
    if (scheme == null || host == null || scheme != other.scheme || host != other.host) {
      return false
    }
    return effectivePort == other.effectivePort
  }

  fun withOriginFrom(base: NormalizedRoute): NormalizedRoute =
    copy(scheme = base.scheme, host = base.host, port = base.port)

  companion object {
    private const val MAX_DECODE_ROUNDS = 3

    fun defaultPort(scheme: String?): Int? =
      when (scheme) {
        "http" -> 80
        "https" -> 443
        else -> null
      }

    fun canonicalHost(rawHost: String): String =
      rawHost.lowercase().replace("[", "").replace("]", "").trimEnd('.')

    private fun isAsciiControl(ch: Char): Boolean = ch.code < 0x20 || ch.code == 0x7F

    private fun pathPart(text: String): String {
      val stop = text.indexOfFirst { it == '?' || it == '#' }
      return if (stop < 0) text else text.substring(0, stop)
    }

    private fun hexValue(b: Byte): Int {
      val c = b.toInt() and 0xFF
      return when (c) {
        in '0'.code..'9'.code -> c - '0'.code
        in 'a'.code..'f'.code -> c - 'a'.code + 10
        in 'A'.code..'F'.code -> c - 'A'.code + 10
        else -> -1
      }
    }

    private fun percentDecodedLossy(text: String): String {
      if (!text.contains('%')) return text
      val input = text.toByteArray(Charsets.UTF_8)
      val out = java.io.ByteArrayOutputStream(input.size)
      var i = 0
      while (i < input.size) {
        if (input[i] == '%'.code.toByte() && i + 2 < input.size) {
          val hi = hexValue(input[i + 1])
          val lo = hexValue(input[i + 2])
          if (hi >= 0 && lo >= 0) {
            out.write((hi shl 4) or lo)
            i += 3
            continue
          }
        }
        out.write(input[i].toInt() and 0xFF)
        i++
      }
      return String(out.toByteArray(), Charsets.UTF_8)
    }

    fun canonicalPath(rawPath: String): String {
      var decoded = rawPath
      for (round in 0 until MAX_DECODE_ROUNDS) {
        val next = percentDecodedLossy(decoded)
        if (next == decoded) break
        decoded = next
      }
      val segments = ArrayList<String>()
      for (seg in decoded.split('/', '\\')) {
        if (seg.isEmpty() || seg == ".") continue
        if (seg == "..") {
          if (segments.isNotEmpty()) segments.removeAt(segments.size - 1)
          continue
        }
        segments.add(seg)
      }
      return "/" + segments.joinToString("/")
    }

    fun parse(raw: String): NormalizedRoute {
      var text = raw.trim { it.isWhitespace() || it.isISOControl() }
      var malformed = false
      if (text.any { isAsciiControl(it) }) {
        malformed = true
        text = text.filter { !isAsciiControl(it) }
      }
      val scheme = urlSchemeOf(text)
      if (scheme == null) {
        return NormalizedRoute(
          scheme = null,
          host = null,
          port = null,
          path = canonicalPath(pathPart(text)),
          isMalformed = true,
        )
      }
      if (scheme.isEmpty()) {
        return NormalizedRoute(
          scheme = null,
          host = null,
          port = null,
          path = canonicalPath(pathPart(text)),
          isMalformed = malformed,
        )
      }
      val colon = text.indexOf(':')
      val remainder = if (colon >= 0) text.substring(colon + 1) else ""
      if (scheme !in WEB_SCHEMES) {
        return NormalizedRoute(
          scheme = scheme,
          host = null,
          port = null,
          path = remainder,
          isMalformed = malformed,
        )
      }
      if (remainder.startsWith("//")) {
        try {
          val uri = java.net.URI(text)
          val rawHost = uri.host
          if (!rawHost.isNullOrEmpty() && uri.rawUserInfo == null) {
            val host = canonicalHost(rawHost)
            val port = if (uri.port != -1) uri.port else null
            if (host.isNotEmpty() && (port == null || port in 1..65535)) {
              return NormalizedRoute(
                scheme = scheme,
                host = host,
                port = port,
                path = canonicalPath(uri.rawPath ?: ""),
                isMalformed = malformed,
              )
            }
          }
        } catch (_: Exception) {}
      }
      var afterAuthority = remainder
      if (afterAuthority.startsWith("//")) {
        afterAuthority = afterAuthority.substring(2)
        val pathStart = afterAuthority.indexOfFirst { it == '/' || it == '?' || it == '#' }
        afterAuthority = if (pathStart < 0) "" else afterAuthority.substring(pathStart)
      }
      return NormalizedRoute(
        scheme = scheme,
        host = null,
        port = null,
        path = canonicalPath(pathPart(afterAuthority)),
        isMalformed = true,
      )
    }
  }
}

private data class RpcAllowPattern(
  val scheme: String?,
  val hostGlob: String?,
  val port: Int?,
  val pathGlob: String,
) {
  fun matches(route: NormalizedRoute, isSameOrigin: Boolean): Boolean {
    if (hostGlob != null) {
      val host = route.host ?: return false
      if (scheme != null && scheme != route.scheme) return false
      if (!GlobRegexCache.matches(hostGlob, host)) return false
      val expectedPort = port ?: NormalizedRoute.defaultPort(route.scheme)
      if (route.effectivePort != expectedPort) return false
    } else if (!isSameOrigin) {
      return false
    }
    return GlobRegexCache.matches(pathGlob, route.path)
  }

  companion object {
    fun parse(raw: String): RpcAllowPattern? {
      val text = raw.trim()
      if (text.isEmpty()) return null
      val sep = text.indexOf("://")
      if (sep < 0) {
        val pathGlob = if (text.startsWith("/") || text.startsWith("*")) text else "/$text"
        return RpcAllowPattern(scheme = null, hostGlob = null, port = null, pathGlob = pathGlob)
      }
      val schemeText = text.substring(0, sep).lowercase()
      val scheme =
        if (schemeText == "*") {
          null
        } else {
          if (schemeText !in WEB_SCHEMES) return null
          schemeText
        }
      val rest = text.substring(sep + 3)
      val slash = rest.indexOf('/')
      var hostPort = (if (slash < 0) rest else rest.substring(0, slash)).lowercase()
      if (hostPort.isEmpty() || hostPort.contains("@")) return null
      var port: Int? = null
      if (!hostPort.endsWith("]")) {
        val colon = hostPort.lastIndexOf(':')
        if (colon >= 0) {
          val parsedPort = hostPort.substring(colon + 1).toIntOrNull()
          if (parsedPort == null || parsedPort !in 1..65535) return null
          port = parsedPort
          hostPort = hostPort.substring(0, colon)
        }
      }
      val hostGlob = NormalizedRoute.canonicalHost(hostPort)
      if (hostGlob.isEmpty()) return null
      val pathText = if (slash < 0) "" else rest.substring(slash)
      return RpcAllowPattern(
        scheme = scheme,
        hostGlob = hostGlob,
        port = port,
        pathGlob = if (pathText.isEmpty()) "/*" else pathText,
      )
    }
  }
}

/**
 * High-performance, JNA-free JNI wrapper for the native Rust AetherHostState. Implements
 * [AutoCloseable] for explicit, deterministic native lifetime management.
 *
 * The `Long` this class holds is a generation-tagged handle into a native side table, not a heap
 * address. That distinction matters most here: node handles were already generation-checked, but
 * they were checked against a viewport that arrived as a raw pointer and was dereferenced first, so
 * a handle surviving [close] used to reach freed memory. Both halves now fail closed.
 */
@androidx.compose.runtime.Stable
class AetherHostState internal constructor(deferNativeInit: Boolean) : AutoCloseable {
  constructor() : this(deferNativeInit = false)

  /**
   * Read on every native call, so a plain field: a reader that sees a stale 0 takes the locked slow
   * path in [getRawHandle]. A viewport created with `deferNativeInit` is initialized on a
   * background thread ([ensureNativeInitialized]) and handed to the UI thread through a
   * [android.os.Handler] message, which publishes the write.
   */
  private var nativeHandle: Long = 0L
  @Volatile private var nativeInitDeferred: Boolean = deferNativeInit
  @Volatile internal var flatScreenUpdateSink: FlatScreenUpdateSink? = null

  private var rawLayoutVersion = 0
  private var _layoutVersion: androidx.compose.runtime.MutableIntState? = null

  /**
   * Bumped when every node must re-render: the tree changed generation (a layout load, a sub-layout
   * splice or a compaction, after which every earlier node handle is dead) or the design tokens /
   * stylesheet were replaced. Data updates never touch this; they bump the [versionOf] the nodes
   * they changed.
   */
  val layoutVersion: androidx.compose.runtime.MutableIntState
    get() =
      _layoutVersion
        ?: androidx.compose.runtime.mutableIntStateOf(rawLayoutVersion).also { _layoutVersion = it }

  /**
   * Bumped after a streamed layout's frame delivered a suspense's content (STATE_SEMANTICS.md §27
   * rule 6): the core may have seeded it, and the viewport root drops its unclaimed seeds once the
   * new content has rendered its first frames, as after a layout load.
   */
  internal val suspenseSeedEpoch: androidx.compose.runtime.MutableIntState =
    androidx.compose.runtime.mutableIntStateOf(0)

  /**
   * One version counter per composed node, keyed by node handle.
   *
   * A node's composable reads its counter once per composition, which subscribes it;
   * [applyDataUpdate] increments the counters of the handles the native side reports as changed, so
   * exactly those composables recompose. Entries are created lazily by the composition and live
   * until the generation changes, when the whole table is dropped because the handles it is keyed
   * by are dead. Nothing releases a single entry: a node that scrolls out and back in reuses it,
   * and the same handle composed in two places shares it. The table is therefore bounded by the
   * number of handles a generation ever mints, which is the same budget that triggers native
   * compaction.
   */
  private var nodeVersions:
    android.util.LongSparseArray<androidx.compose.runtime.MutableIntState>? =
    null

  /** The version state of [handle], created on first use. */
  fun versionOf(handle: Long): androidx.compose.runtime.IntState =
    synchronized(this) {
      val map =
        nodeVersions
          ?: android.util.LongSparseArray<androidx.compose.runtime.MutableIntState>().also {
            nodeVersions = it
          }
      map.get(handle) ?: androidx.compose.runtime.mutableIntStateOf(0).also { map.put(handle, it) }
    }

  /**
   * The edit at which each handle was last reported changed ([invalidateNodes]). Unlike
   * [nodeVersions] this is plain data, not snapshot state: reading it subscribes nothing, and it is
   * written for every changed handle, including nodes that never created a version state. Guarded
   * by `this`; dropped with [nodeVersions] when the generation changes.
   */
  private var nodeEditStamps: android.util.LongSparseArray<Int>? = null
  private var nodeEditStampsRead = false
  private var editCount = 0

  /**
   * A stamp that changes whenever [handle] is patched under the current generation (`0` if it has
   * not been). For composition-side caches of values derived from a node's data; pair it with
   * [layoutVersion], which covers a new generation.
   */
  internal fun nodeEditStamp(handle: Long): Int =
    synchronized(this) {
      nodeEditStampsRead = true
      val stamps = nodeEditStamps ?: return 0
      if (stamps.size() == 0) 0 else stamps.get(handle, 0)
    }

  /**
   * Like [nodeEditStamps], but written only for edits that can change the node's measured layout: a
   * handle the core reports paint-only ([UpbTreeBridge.nativeTakeDirtyPhases] without
   * [STYLE_PHASE_LAYOUT] or [STYLE_PHASE_TEXT], e.g. a class swap that only changes the background)
   * keeps its stamp, so layout-side caches keyed by it ([flexItemModifierSlots]) survive and the
   * node is redrawn without a relayout.
   */
  private var nodeLayoutStamps: android.util.LongSparseArray<Int>? = null
  private var nodeLayoutStampsRead = false

  /**
   * A stamp that changes whenever [handle] is patched in a way that may change its layout under the
   * current generation (`0` if it has not been). Pair it with [layoutVersion].
   */
  internal fun nodeLayoutStamp(handle: Long): Int =
    synchronized(this) {
      nodeLayoutStampsRead = true
      val stamps = nodeLayoutStamps ?: return 0
      if (stamps.size() == 0) 0 else stamps.get(handle, 0)
    }

  /**
   * The core's dirty phases of [changed] (one `STYLE_PHASE_*` byte each), or null when they could
   * not all be read (no viewport, a stale tree): every node then counts as fully dirty.
   */
  private fun takeDirtyPhases(vp: Long, changed: LongArray): ByteArray? {
    if (vp == 0L) return null
    val out = ByteArray(changed.size)
    return if (UpbTreeBridge.nativeTakeDirtyPhases(vp, changed, out) == changed.size) out else null
  }

  internal class FlexItemModifierCacheEntry(
    val nodeHandle: Long,
    val vp: Long,
    val childFlags: Long,
    val isHorizontal: Boolean,
    val layoutVersion: Int,
    val nodeLayoutStamp: Int,
    val element: androidx.compose.ui.Modifier,
  )

  /**
   * Paint values shared per paint facet id (AetherHost.kt `leanPaintEntry`), indexed by `paintId
   * and 1023`. Main-thread only, like [flexItemModifierSlots].
   */
  private var _leanPaintSlots: Array<LeanPaintEntry?>? = null
  internal val leanPaintSlots: Array<LeanPaintEntry?>
    get() = _leanPaintSlots ?: arrayOfNulls<LeanPaintEntry>(1024).also { _leanPaintSlots = it }

  /**
   * Borders shared per (layout facet id, paint facet id) (AetherHost.kt `leanBorderEntry`): width
   * and style are layout, color is paint. Cleared with [leanPaintSlots].
   */
  private var _leanBorderSlots: Array<LeanBorderEntry?>? = null
  internal val leanBorderSlots: Array<LeanBorderEntry?>
    get() = _leanBorderSlots ?: arrayOfNulls<LeanBorderEntry>(256).also { _leanBorderSlots = it }

  internal val backdropBlurScope = BackdropBlurScope()

  private var _suspenseFallbackNear:
    androidx.compose.runtime.snapshots.SnapshotStateMap<String, Boolean>? =
    null

  /**
   * Whether each pending `SUSPENSE`'s shown `FALLBACK` is within a viewport of the screen, keyed by
   * suspense id ([suspenseFallbackProbe]). A lazy view its content hides waits on this instead of
   * its own box, which it does not have (STATE_SEMANTICS.md "Lazy view loading").
   */
  internal val suspenseFallbackNear:
    androidx.compose.runtime.snapshots.SnapshotStateMap<String, Boolean>
    get() =
      _suspenseFallbackNear
        ?: androidx.compose.runtime.mutableStateMapOf<String, Boolean>().also {
          _suspenseFallbackNear = it
        }

  /**
   * Bumped when what a paint facet id resolves to changes without a new generation: a color scheme
   * restyle re-resolves themed tokens under the same facet ids. Part of [leanPaintSlots]' key.
   */
  internal var paintEpoch = 0
    private set

  private var _paintEpochState: androidx.compose.runtime.MutableIntState? = null
  internal val paintEpochState: androidx.compose.runtime.MutableIntState
    get() =
      _paintEpochState
        ?: androidx.compose.runtime.mutableIntStateOf(paintEpoch).also { _paintEpochState = it }

  /** The screen that `position: fixed` nodes are placed against ([OutOfFlowPlacement]). */
  internal var fixedFrame: FixedFrame? = null

  private var _flexItemModifierSlots: Array<FlexItemModifierCacheEntry?>? = null
  internal val flexItemModifierSlots: Array<FlexItemModifierCacheEntry?>
    get() =
      _flexItemModifierSlots
        ?: arrayOfNulls<FlexItemModifierCacheEntry>(4096).also { _flexItemModifierSlots = it }

  /**
   * Invalidates the caches and version states of [changed] nodes after the native tree published a
   * new revision under the same generation.
   */
  private fun invalidateNodes(
    vp: Long,
    changed: LongArray,
    isStructuralPatch: Boolean = true,
    skipListener: ((changed: LongArray) -> Unit)? = null,
  ) {
    if (changed.isEmpty()) return
    val textSlots = annotatedTextSlots
    val flexSlots = _flexItemModifierSlots
    val protos = _cachedNodeProtos
    val bindings = _cachedTypedStateBindings
    val actions = _cachedNodeActions
    // A paint-only node keeps its layout-side caches: no relayout, only a redraw.
    val phases =
      if (flexSlots != null || nodeLayoutStampsRead) takeDirtyPhases(vp, changed) else null
    val layoutPhases = STYLE_PHASE_LAYOUT or STYLE_PHASE_TEXT
    if (PerfFlags.optimizedUpdates) {
      if (textSlots != null || flexSlots != null) {
        for (i in changed.indices) {
          val h = changed[i]
          if (textSlots != null) {
            val idx = h.toInt() and 511
            if (textSlots[idx]?.handle == h) {
              textSlots[idx] = null
            }
          }
          if (flexSlots != null && (phases == null || (phases[i].toInt() and layoutPhases) != 0)) {
            val flexIdx = h.toInt() and 4095
            if (flexSlots[flexIdx]?.nodeHandle == h) {
              flexSlots[flexIdx] = null
            }
          }
        }
      }
      if (protos != null && protos.isNotEmpty()) {
        for (h in changed) {
          protos.remove(h)
        }
      }
      if (isStructuralPatch) {
        if (bindings != null && bindings.isNotEmpty()) {
          for (h in changed) {
            bindings.remove(h)
          }
        }
        if (actions != null && actions.isNotEmpty()) {
          for (h in changed) {
            actions.remove(h)
          }
        }
      }
      evictUpbTreeNodeCachesBatch(vp, changed, evictBindings = isStructuralPatch)
    } else {
      for (i in changed.indices) {
        val h = changed[i]
        if (textSlots != null) {
          val idx = h.toInt() and 511
          if (textSlots[idx]?.handle == h) {
            textSlots[idx] = null
          }
        }
        if (flexSlots != null && (phases == null || (phases[i].toInt() and layoutPhases) != 0)) {
          val flexIdx = h.toInt() and 4095
          if (flexSlots[flexIdx]?.nodeHandle == h) {
            flexSlots[flexIdx] = null
          }
        }
        protos?.remove(h)
        bindings?.remove(h)
        actions?.remove(h)
        evictUpbTreeNodeCaches(vp, h)
      }
    }
    var restyledStaticNode = false
    if (vp != 0L) {
      for (i in changed.indices) {
        val h = changed[i]
        if ((UpbTreeBridge.nativeTreeRenderFlags(vp, h) and RENDER_FLAG_MAY_BE_INVALIDATED) == 0L) {
          restyledStaticNode = true
          break
        }
      }
    }
    if (restyledStaticNode) {
      annotatedTextSlots?.fill(null)
      _leanPaintSlots?.fill(null)
      _leanBorderSlots?.fill(null)
    }
    synchronized(this) {
      if (restyledStaticNode) {
        paintEpoch++
        _paintEpochState?.intValue = paintEpoch
      }
      val versions = nodeVersions
      if (versions != null || nodeEditStampsRead || nodeLayoutStampsRead) {
        val stamp = ++editCount
        val stamps =
          if (nodeEditStampsRead) {
            nodeEditStamps ?: android.util.LongSparseArray<Int>().also { nodeEditStamps = it }
          } else {
            null
          }
        val layoutStamps =
          if (nodeLayoutStampsRead) {
            nodeLayoutStamps ?: android.util.LongSparseArray<Int>().also { nodeLayoutStamps = it }
          } else {
            null
          }
        for (i in changed.indices) {
          val h = changed[i]
          versions?.get(h)?.let { it.intValue++ }
          stamps?.put(h, stamp)
          val mayRelayout = phases == null || (phases[i].toInt() and layoutPhases) != 0
          if (layoutStamps != null && mayRelayout) {
            layoutStamps.put(h, stamp)
          }
        }
        if (versions != null && versions.size() > 4096 && vp != 0L) {
          for (i in versions.size() - 1 downTo 0) {
            val h = versions.keyAt(i)
            if (!UpbTreeBridge.nativeTreeIsValid(vp, h)) {
              versions.removeAt(i)
              stamps?.delete(h)
              layoutStamps?.delete(h)
            }
          }
        }
      }
    }
    val primary = primaryNodeChangeListener
    if (primary != null && primary !== skipListener) {
      primary.invoke(changed)
    }
    val extras = extraNodeChangeListeners
    if (extras != null) {
      for (i in 0 until extras.size) {
        val listener = extras[i]
        if (listener !== skipListener) {
          listener(changed)
        }
      }
    }
  }

  internal fun invalidateNodesFromBackgroundBuild(
    vp: Long,
    changed: LongArray,
    skipListener: (changed: LongArray) -> Unit,
  ) {
    invalidateNodes(vp, changed, isStructuralPatch = false, skipListener = skipListener)
  }

  /**
   * Called with the handles of every data update, after their [versionOf] states were bumped, on
   * the thread that applied the update. For View-hosted content that does not subscribe to node
   * versions: the flat canvas list (FlatCanvasHost.kt) rebinds bound items whose subtree contains a
   * changed handle. Edits under a new generation are not reported; [layoutVersion] covers them.
   */
  @Volatile private var primaryNodeChangeListener: ((changed: LongArray) -> Unit)? = null
  private var extraNodeChangeListeners:
    java.util.concurrent.CopyOnWriteArrayList<(changed: LongArray) -> Unit>? =
    null

  internal fun addNodeChangeListener(listener: (changed: LongArray) -> Unit) {
    synchronized(this) {
      val primary = primaryNodeChangeListener
      if (primary == null && extraNodeChangeListeners == null) {
        primaryNodeChangeListener = listener
        return
      }
      if (primary === listener) return
      val extras =
        extraNodeChangeListeners
          ?: java.util.concurrent.CopyOnWriteArrayList<(changed: LongArray) -> Unit>().also {
            extraNodeChangeListeners = it
          }
      extras.addIfAbsent(listener)
    }
  }

  internal fun removeNodeChangeListener(listener: (changed: LongArray) -> Unit) {
    synchronized(this) {
      if (primaryNodeChangeListener === listener) {
        val extras = extraNodeChangeListeners
        if (extras != null && extras.isNotEmpty()) {
          primaryNodeChangeListener = extras.removeAt(0)
        } else {
          primaryNodeChangeListener = null
        }
        return
      }
      extraNodeChangeListeners?.remove(listener)
    }
  }

  /** Bumps [layoutVersion] and forgets every handle-keyed state: the generation changed. */
  internal fun onGenerationChanged() {
    cachedScriptModule = null
    annotatedTextSlots?.let { java.util.Arrays.fill(it, null) }
    _flexItemModifierSlots?.let { java.util.Arrays.fill(it, null) }
    _leanPaintSlots?.let { java.util.Arrays.fill(it, null) }
    _leanBorderSlots?.let { java.util.Arrays.fill(it, null) }
    synchronized(this) {
      nodeVersions?.clear()
      nodeEditStamps?.clear()
      nodeLayoutStamps?.clear()
    }
    rawLayoutVersion++
    val nextVer = rawLayoutVersion
    val stateHolder = _layoutVersion
    if (stateHolder != null) {
      if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) {
        stateHolder.intValue = nextVer
      } else {
        androidx.compose.runtime.snapshots.Snapshot.withMutableSnapshot {
          stateHolder.intValue = nextVer
        }
      }
    }
    AgentTools.onViewportGenerationChanged(this)
  }

  @Volatile private var closed = false
  private var uiJob: kotlinx.coroutines.CompletableJob? = null
  private var _uiScope: CoroutineScope? = null

  /** Main-thread work owned by this viewport, cancelled by [close]. */
  internal val uiScope: CoroutineScope
    get() {
      _uiScope?.let {
        return it
      }
      return synchronized(this) {
        _uiScope
          ?: run {
            val job = SupervisorJob()
            if (closed) job.cancel()
            uiJob = job
            CoroutineScope(Dispatchers.Main + job).also { _uiScope = it }
          }
      }
    }

  /**
   * Whether the current route is trusted. Pushed to the attached [StateStore]
   * ([StateStore.setRouteTrusted]) so expression reads of `storage.*` / `session.*` resolve inside
   * `sandbox.` on an untrusted route, as writes already do.
   *
   * Defaults to untrusted, as on iOS and web. The SDK sets it from the route's own trust whenever
   * it installs a route ([applyResolvedRoute], navigation): `sandbox.trusted_routes` as stamped in
   * the app's bundle, or the app server's `X-Aether-Trust`. Hosts install routes through
   * [applyResolvedRoute] rather than setting this themselves.
   */
  @Volatile
  var isTrusted: Boolean = false
    set(value) {
      field = value
      attachedStateStore?.let { store -> runCatching { store.setRouteTrusted(value) } }
    }

  /** This viewport's transient user activation; see [UserActivation]. */
  val userActivation = UserActivation()

  /**
   * The blur commit of the focused text field, or null: what losing focus would do (write the bound
   * state, fire `onChange` if the value changed). A tap runs it before its own action
   * ([flushLiveFormDrafts]), so a handler reads what the user typed, as after a browser blur.
   */
  @Volatile private var pendingInputCommit: (() -> Unit)? = null

  internal fun setPendingInputCommit(commit: () -> Unit) {
    pendingInputCommit = commit
  }

  /** Clears [commit] if it is still the pending one (a newer field may have taken focus). */
  internal fun clearPendingInputCommit(commit: () -> Unit) {
    if (pendingInputCommit === commit) pendingInputCommit = null
  }

  /** Runs the focused field's blur commit, if any. The field stays focused. */
  internal fun flushPendingInputCommit() {
    pendingInputCommit?.invoke()
  }

  /** A route's trust: what [isTrusted], [allowedRpc] and [currentRoute] are while it shows. */
  class RouteTrust(val isTrusted: Boolean, val allowedRpc: List<String>, val route: String)

  /** The current route's trust, kept with a screen on the back stack to restore on pop. */
  internal fun routeTrust(): RouteTrust = RouteTrust(isTrusted, allowedRpc, currentRoute)

  internal fun restoreRouteTrust(trust: RouteTrust) {
    // Write `allowedRpc` and `isTrusted` before `@Volatile currentRoute` so readers observing the
    // new route from another thread also observe its trust and RPC allowlist.
    allowedRpc = trust.allowedRpc
    isTrusted = trust.isTrusted && trustCeiling
    currentRoute = trust.route
  }

  /**
   * The origin of the app this viewport shows, when it is not the host's own: a developer host
   * (`"app_kind": "dev_host"`) shows each origin it opens in a session of its own, with its own
   * viewport and state store. Null for the host's own routes.
   *
   * In such a session the app's sensitive capabilities (camera, clipboard reads, location) ask the
   * user first, per origin ([capabilityConsent]), and the app cannot open other origins in-app.
   */
  @Volatile
  var sessionOrigin: String? = null
    set(value) {
      field = value
      if (value != null) attachedStateStore?.let { runCatching { it.refuseHostEvents() } }
    }

  /**
   * Optional per-viewport override mirroring `AppPolicy.allowLoopbackHttp` (default false): allows
   * plain `http://` script fetches to strict loopback hosts (`127.0.0.1`, `localhost`, `::1`) when
   * [isTrusted], not an MCP App guest, and [sessionOrigin] is null.
   */
  @Volatile var allowLoopbackHttp: Boolean = false

  /**
   * The most trust any route in this viewport gets: false keeps every route untrusted whatever its
   * source says (a developer opened a foreign app as untrusted). True by default: routes get their
   * own trust.
   */
  @Volatile var trustCeiling: Boolean = true

  /**
   * The core native asset scope this viewport's layouts ingest styles and tokens into: 0 for the
   * host app, the id [LayoutCache.beginSessionNativeAssets] returned for a [sessionOrigin]
   * session's viewport. A layout for a session that has since closed is then refused its styles
   * instead of restyling the host.
   */
  @Volatile var nativeAssetScope: Long = 0L

  /**
   * The host-driven history this viewport's NAVIGATE commands record into: the process-wide
   * [NavigationHistoryStack] for the host app, a [NavigationHistory] of its own for a
   * [sessionOrigin] session's viewport, so the session's screens never enter the host's history.
   */
  @Volatile var navigationHistory: NavigationHistory = NavigationHistoryStack

  /** Pushes [nativeAssetScope] to the native side before it parses a layout. */
  internal fun syncNativeAssetScope(handle: Long) {
    nativeSetNativeAssetScope(handle, nativeAssetScope)
  }

  /**
   * Asks the user before a [sessionOrigin] app uses a sensitive capability; see
   * [CapabilityConsent].
   */
  @Volatile var capabilityConsent: CapabilityConsent? = null

  /**
   * Runs [granted] once [capability] may be used: right away for the host's own routes, after the
   * user allows it for a [sessionOrigin] app, and never (running [denied]) when the user refuses or
   * no [capabilityConsent] is installed to ask.
   */
  internal fun withCapabilityConsent(capability: String, denied: () -> Unit, granted: () -> Unit) {
    val origin = sessionOrigin ?: return granted()
    val consent = capabilityConsent
    if (consent == null) {
      Log.w("No CapabilityConsent is installed to ask about $capability; refusing it.")
      denied()
      return
    }
    consent.request(origin, capability) { allowed -> if (allowed) granted() else denied() }
  }

  /** The serialized layout the host installed through [applyResolvedRoute], for the back stack. */
  @Volatile internal var currentLayoutBytes: ByteArray? = null

  /**
   * Trust of routes the SDK resolved and queued on the router, by path, until the navigation
   * command that shows them applies it (`AetherHost`).
   */
  private val pendingRouteTrust = java.util.concurrent.ConcurrentHashMap<String, RouteTrust>()

  internal fun putPendingRouteTrust(path: String, trust: RouteTrust) {
    pendingRouteTrust[path] = trust
  }

  internal fun takePendingRouteTrust(path: String): RouteTrust? = pendingRouteTrust.remove(path)

  /** The store [setStateStore] attached, so [isTrusted] can reach it. */
  @Volatile private var attachedStateStore: StateStore? = null
  @Volatile var allowedRpc: List<String> = emptyList()
  @Volatile var currentRoute: String = ""
  @Volatile var serverBaseUrl: String = ""

  /**
   * Reloads a route through the host (`AetherHost`'s `onRefreshRequired`), installed by the canvas
   * while it is composed. `SET_LOCALE` calls it directly so a language switch never depends on the
   * router's queued `RefreshViewport` being polled.
   */
  @Volatile internal var routeRefreshHandler: ((String) -> Unit)? = null

  /**
   * The color scheme this viewport is styled for (an in-app `sys.theme` toggle included), or null
   * before the canvas picks one. Compose islands the viewport mounts outside the canvas's
   * composition (flat list items, flat screens) theme themselves from this, so they never fall back
   * to the system setting.
   */
  private val darkSchemeState = androidx.compose.runtime.mutableStateOf<Boolean?>(null)

  /** [darkSchemeState], or [systemDark] when the canvas has not picked a scheme yet. */
  fun isDarkScheme(systemDark: Boolean): Boolean = darkSchemeState.value ?: systemDark

  @Volatile var windowWidthDp: Float = 0f
  @Volatile var windowHeightDp: Float = 0f
  @Volatile private var lastLayoutApplyStartNs: Long = 0L

  internal fun recordLayoutApplyStartNs(startNs: Long) {
    lastLayoutApplyStartNs = startNs
  }

  internal fun consumeLayoutApplyStartNs(): Long? {
    val recorded = lastLayoutApplyStartNs
    if (recorded == 0L) return null
    lastLayoutApplyStartNs = 0L
    return recorded
  }

  fun isRpcAllowed(endpoint: String): Boolean {
    if (isTrusted) return true
    if (allowedRpc.isEmpty()) return false
    val route = NormalizedRoute.parse(endpoint)
    if (route.isMalformed) return false
    if (route.scheme != null && route.scheme !in WEB_SCHEMES) return false
    val base = if (serverBaseUrl.isNotBlank()) NormalizedRoute.parse(serverBaseUrl) else null
    val effective: NormalizedRoute
    val isSameOrigin: Boolean
    if (route.host == null) {
      effective = if (base != null && !base.isMalformed) route.withOriginFrom(base) else route
      isSameOrigin = true
    } else {
      effective = route
      isSameOrigin = base != null && !base.isMalformed && route.hasSameOrigin(base)
    }
    for (pattern in allowedRpc) {
      val allow = RpcAllowPattern.parse(pattern) ?: continue
      if (allow.matches(effective, isSameOrigin)) return true
    }
    return false
  }

  @androidx.compose.runtime.Immutable
  data class DialogModel(
    val title: String,
    val message: String,
    val buttons: List<DialogButton> = emptyList(),
    val onDismiss: () -> Unit = {},
  )

  @androidx.compose.runtime.Immutable
  data class DialogButton(
    val text: String,
    val action: String? = null,
    val isPrimary: Boolean = false,
  )

  private var _untrustedDialog: androidx.compose.runtime.MutableState<DialogModel?>? = null
  val untrustedDialog: androidx.compose.runtime.MutableState<DialogModel?>
    get() =
      _untrustedDialog
        ?: androidx.compose.runtime.mutableStateOf<DialogModel?>(null).also {
          _untrustedDialog = it
        }

  var blockedHostRoutes: List<String> = DEFAULT_BLOCKED_HOST_ROUTES

  fun isDestinationAllowed(target: String): Boolean {
    if (isTrusted) return true
    val route = NormalizedRoute.parse(target)
    if (route.isMalformed) return false
    if (route.scheme != null && route.scheme !in WEB_SCHEMES) return false
    val clean = route.path.lowercase()
    for (pattern in blockedHostRoutes) {
      val p = pattern.trim().lowercase()
      if (p.endsWith("*")) {
        val prefix = p.dropLast(1)
        val bare = prefix.trim('/')
        if (
          clean.startsWith(prefix) ||
            (bare.isNotEmpty() && (clean == "/$bare" || clean == bare))
        ) {
          return false
        }
      } else {
        if (clean == p) return false
      }
    }
    return true
  }

  private var _formContext:
    java.util.concurrent.ConcurrentHashMap<
      String,
      java.util.concurrent.ConcurrentHashMap<String, Any>,
    >? =
    null
  val formContext:
    java.util.concurrent.ConcurrentHashMap<
      String,
      java.util.concurrent.ConcurrentHashMap<String, Any>,
    >
    get() =
      _formContext
        ?: synchronized(this) {
          _formContext
            ?: java.util.concurrent
              .ConcurrentHashMap<String, java.util.concurrent.ConcurrentHashMap<String, Any>>()
              .also { _formContext = it }
        }

  internal var _cachedNodeProtos:
    java.util.concurrent.ConcurrentHashMap<Long, List<ClientAction>>? =
    null

  /**
   * Decoded [ClientAction] list cache for the few readers that need a node's actions, keyed by node
   * handle and cleared on every layout load.
   */
  val cachedNodeProtos: java.util.concurrent.ConcurrentHashMap<Long, List<ClientAction>>
    get() =
      _cachedNodeProtos
        ?: synchronized(this) {
          _cachedNodeProtos
            ?: java.util.concurrent.ConcurrentHashMap<Long, List<ClientAction>>().also {
              _cachedNodeProtos = it
            }
        }

  internal var _cachedTypedStateBindings:
    java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>? =
    null
  internal val cachedTypedStateBindings:
    java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>
    get() =
      _cachedTypedStateBindings
        ?: synchronized(this) {
          _cachedTypedStateBindings
            ?: java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>().also {
              _cachedTypedStateBindings = it
            }
        }

  internal var _cachedNodeActions:
    java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>? =
    null
  internal val cachedNodeActions: java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>
    get() =
      _cachedNodeActions
        ?: synchronized(this) {
          _cachedNodeActions
            ?: java.util.concurrent.ConcurrentHashMap<Long, Map<String, String>>().also {
              _cachedNodeActions = it
            }
        }

  private var annotatedTextSlots: Array<AnnotatedTextCacheEntry?>? = null

  internal fun getCachedAnnotatedText(
    handle: Long,
    textTransformCode: Int,
    rawLabel: String,
  ): AnnotatedTextCacheEntry? {
    val slots = annotatedTextSlots ?: return null
    val entry = slots[handle.toInt() and 511] ?: return null
    if (
      entry.handle == handle &&
        entry.textTransformCode == textTransformCode &&
        entry.rawLabel == rawLabel
    ) {
      return entry
    }
    return null
  }

  internal fun putCachedAnnotatedText(
    handle: Long,
    textTransformCode: Int,
    rawLabel: String,
    transformedLabel: String,
    annotated: androidx.compose.ui.text.AnnotatedString?,
  ): AnnotatedTextCacheEntry {
    val entry =
      AnnotatedTextCacheEntry(
        handle = handle,
        textTransformCode = textTransformCode,
        rawLabel = rawLabel,
        transformedLabel = transformedLabel,
        annotated = annotated,
      )
    val slots =
      annotatedTextSlots
        ?: arrayOfNulls<AnnotatedTextCacheEntry>(512).also { annotatedTextSlots = it }
    slots[handle.toInt() and 511] = entry
    return entry
  }

  fun registerFormField(formId: String, fieldName: String, value: Any?) {
    val form =
      formContext.computeIfAbsent(formId) { java.util.concurrent.ConcurrentHashMap<String, Any>() }
    if (value != null) {
      form[fieldName] = value
    } else {
      form.remove(fieldName)
    }
  }

  /**
   * The registered live values of form [formId] by field name, sorted; empty when nothing
   * registered. Feeds `collectFormData`, which layers the arena's other members on top.
   */
  fun getFormData(formId: String): Map<String, String> {
    val fields = java.util.TreeMap<String, String>()
    _formContext?.get(formId)?.forEach { (k, v) -> fields[k] = v.toString() }
    return fields
  }

  init {
    if (!deferNativeInit) {
      ensureNativeInitialized()
    }
  }

  internal fun ensureNativeInitialized(): Long {
    val existing = nativeHandle
    if (existing != 0L) return existing
    synchronized(this) {
      if (closed) throw IllegalStateException("AetherHostState has been closed!")
      var handle = nativeHandle
      if (handle != 0L) return handle
      JniSafe.ensureNativeLoaded()
      handle = nativeCreate()
      if (handle == 0L) throw OutOfMemoryError("Failed to allocate native AetherHostState")
      nativeHandle = handle
      nativeInitDeferred = false
      registerViewportHandle(handle)
      syncRepeaterWindow()
      return handle
    }
  }

  /** Retrieves the native handle. */
  fun getRawHandle(): Long {
    val handle = nativeHandle
    return if (handle != 0L) handle else rawHandleSlow()
  }

  /**
   * [getRawHandle] when the plain read saw 0: re-reads under the lock, then creates a deferred
   * viewport's native side, or throws if this viewport was closed.
   */
  private fun rawHandleSlow(): Long =
    synchronized(this) {
      val handle = nativeHandle
      when {
        handle != 0L -> handle
        nativeInitDeferred && !closed -> ensureNativeInitialized()
        else -> throw IllegalStateException("AetherHostState has been closed!")
      }
    }

  /**
   * The native handle, or 0 once this viewport is closed (or while a deferred viewport's background
   * cold boot has not created it yet).
   *
   * For callers that cannot throw, such as a composition that may recompose during teardown. Every
   * native read treats 0 as "no tree" and answers with a default value. It never creates the native
   * side: doing so from the UI thread would race the cold-boot thread that is filling the tree.
   */
  fun getRawHandleOrZero(): Long = nativeHandle

  /**
   * Associates the state store with this viewport state natively, and tells the store the route's
   * trust ([isTrusted]).
   */
  fun setStateStore(stateStore: StateStore) {
    val handle = getRawHandle()
    try {
      nativeSetStateStore(handle, stateStore.getRawHandle())
      attachedStateStore = stateStore
      stateStore.setRouteTrusted(isTrusted)
      if (sessionOrigin != null) stateStore.refuseHostEvents()
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /**
   * Applies a serialized `TreePatches` batch of tree edits and invalidates exactly what changed.
   *
   * The native side applies each op copy-on-write under the current generation and reports the
   * handles whose node or child run changed; only those nodes' [versionOf] states are bumped, so
   * only their composables recompose. Inserting or removing the root swaps the tree instead: the
   * generation changes, every handle is reissued, and the composition is invalidated as a whole
   * through [onGenerationChanged]. Returns the changed handles, sorted (empty after a swap or a
   * failed batch, which the native side logs).
   */
  fun applyTreePatches(patchesBytes: ByteArray): LongArray {
    val handle = getRawHandle()
    try {
      val generationBefore = UpbTreeBridge.nativeTreeGeneration(handle)
      syncRepeaterWindow()
      syncNativeAssetScope(handle)
      val changed = nativeApplyTreePatches(handle, patchesBytes) ?: EMPTY_LONG_ARRAY
      TokenResolver.syncGeneration()
      if (UpbTreeBridge.nativeTreeGeneration(handle) != generationBefore) {
        registerViewportHandle(handle)
        _cachedNodeProtos?.clear()
        _cachedTypedStateBindings?.clear()
        _cachedNodeActions?.clear()
        clearUpbTreeNodeCaches()
        onGenerationChanged()
      } else {
        invalidateNodes(handle, changed)
      }
      return changed
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Applies a serialized `TreePatches` batch (or a `LayoutResponse` envelope carrying
   * `tree_patches`) on the calling background thread and invalidates the changed handles on
   * `Dispatchers.Main`, matching [applyChangedKeysFromBackground].
   */
  suspend fun applyTreePatchesFromBackground(patchesBytes: ByteArray): LongArray {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    val generationBefore: Int
    val changed: LongArray
    val generationChanged: Boolean
    try {
      generationBefore = UpbTreeBridge.nativeTreeGeneration(handle)
      syncRepeaterWindow()
      syncNativeAssetScope(handle)
      changed = nativeApplyTreePatches(handle, patchesBytes) ?: EMPTY_LONG_ARRAY
      TokenResolver.syncGeneration()
      generationChanged = UpbTreeBridge.nativeTreeGeneration(handle) != generationBefore
    } finally {
      JniSafe.reachabilityFence(this)
    }
    if (generationChanged || changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        if (getRawHandleOrZero() == handle) {
          if (generationChanged) {
            registerViewportHandle(handle)
            _cachedNodeProtos?.clear()
            _cachedTypedStateBindings?.clear()
            _cachedNodeActions?.clear()
            clearUpbTreeNodeCaches()
            onGenerationChanged()
          } else {
            invalidateNodes(handle, changed)
          }
        }
      }
    }
    return changed
  }

  /**
   * Hands [PerfFlags.repeaterWindow] to the native side before a layout mounts: while lazy
   * scrolling is on, a repeater under a vertical `ScrollView` mounts only that many items, and the
   * scroll mounts the rest through [materializeRepeaterFromBackground]. 0 mounts everything.
   */
  internal fun syncRepeaterWindow() {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return
    // A custom ScrollView builder never mounts the rest of a windowed repeater, so it gets every
    // item up front.
    val window =
      if (PerfFlags.lazyScrollByDefault && !ComponentRegistry.hasCustomOverride("SCROLL_VIEW")) {
        PerfFlags.repeaterWindow
      } else {
        0
      }
    try {
      nativeSetRepeaterWindow(handle, window.coerceAtLeast(0))
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * How many items of the repeater (`EACH`) at [nodeHandle] are not mounted yet because of its
   * window ([PerfFlags.repeaterWindow]); 0 for any other node.
   */
  fun repeaterPending(nodeHandle: Long): Int {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return 0
    try {
      return nativeRepeaterPending(handle, nodeHandle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Mounts [more] further items of the windowed repeater at [nodeHandle] (every remaining item when
   * [more] is negative) synchronously on the calling thread, without dispatching node-change
   * listeners. Used when an eager scroll view needs all repeater items materialized immediately
   * before planning its items.
   */
  internal fun materializeRepeaterSync(nodeHandle: Long, more: Int = -1): LongArray {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    try {
      return nativeMaterializeRepeater(handle, nodeHandle, more) ?: EMPTY_LONG_ARRAY
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Mounts [more] further items of the windowed repeater at [nodeHandle] (every remaining item when
   * [more] is negative) on the calling background thread, appended after the mounted ones, and
   * invalidates the nodes that changed on `Dispatchers.Main`, like
   * [applyChangedKeysFromBackground]. Returns the changed handles.
   */
  internal suspend fun materializeRepeaterFromBackground(nodeHandle: Long, more: Int): LongArray {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    val changed =
      try {
        nativeMaterializeRepeater(handle, nodeHandle, more) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
      }
    if (changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        if (getRawHandleOrZero() == handle) {
          invalidateNodes(handle, changed, isStructuralPatch = false)
        }
      }
    }
    return changed
  }

  /**
   * Mounts the windowed-repeater rows a scroll to [targetId] needs, on the calling background
   * thread: when [targetId] names a row past the mounted window, or a node inside one, the core
   * mounts up to that row plus [lookahead] more (row ids are deterministic, so it finds the row
   * without mounting the rest of the list). The nodes that changed are invalidated on
   * `Dispatchers.Main`, like [materializeRepeaterFromBackground]. Returns the changed handles;
   * empty when [targetId] is mounted already or names no repeater row.
   */
  internal suspend fun revealIdFromBackground(targetId: String, lookahead: Int): LongArray {
    val handle = getRawHandleOrZero()
    if (handle == 0L || targetId.isEmpty()) return EMPTY_LONG_ARRAY
    val changed =
      try {
        nativeRevealId(handle, targetId, lookahead.coerceAtLeast(0)) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
      }
    if (changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        if (getRawHandleOrZero() == handle) {
          invalidateNodes(handle, changed, isStructuralPatch = false)
        }
      }
    }
    return changed
  }

  /** Retrieves the native root node ID if available. */
  fun getRootNodeId(): String? {
    val handle = getRawHandle()
    try {
      return nativeGetRootNodeId(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Retrieves the serialized UINode binary Protobuf bytes for a specific node lazily. */
  fun getNodeProto(nodeId: String): ByteArray {
    val handle = getRawHandle()
    try {
      return nativeGetNodeProto(handle, nodeId) ?: ByteArray(0)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Serializes a `UIScreen` envelope whose `root` is the subtree rooted at [nodeId] with [screenId]
   * and [title] set.
   */
  fun getRouteEnvelope(nodeId: String, screenId: String, title: String): ByteArray {
    val handle = getRawHandle()
    try {
      return nativeGetRouteEnvelope(handle, nodeId, screenId, title) ?: ByteArray(0)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Retrieves a theme variable from the active theme. */
  fun getThemeVariable(key: String): String? {
    val handle = getRawHandle()
    try {
      return nativeGetThemeVariable(handle, key)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  private var scratchChangedBuf: LongArray? = null
  private var changedSlicesByLen: Array<LongArray?>? = null

  private fun obtainScratchChangedBuf(): LongArray =
    scratchChangedBuf ?: LongArray(64).also { scratchChangedBuf = it }

  private fun drainChangedWithOverflow(handle: Long, buf: LongArray): LongArray {
    val overflow = nativeTakeOverflowChangedHandles()
    if (overflow != null && overflow.isNotEmpty()) {
      val all = LongArray(buf.size + overflow.size)
      System.arraycopy(buf, 0, all, 0, buf.size)
      System.arraycopy(overflow, 0, all, buf.size, overflow.size)
      return all
    }
    val root = UpbTreeBridge.nativeTreeRoot(handle)
    return if (root >= 0L) longArrayOf(root) else EMPTY_LONG_ARRAY
  }

  private fun copyChangedSlice(handle: Long, buf: LongArray, n: Int): LongArray {
    if (n <= 0) return EMPTY_LONG_ARRAY
    if (n <= buf.size) {
      val slice = LongArray(n)
      System.arraycopy(buf, 0, slice, 0, n)
      return slice
    }
    return drainChangedWithOverflow(handle, buf)
  }

  private fun finalizeChangedSlice(handle: Long, buf: LongArray, n: Int): LongArray {
    if (n <= 0) return EMPTY_LONG_ARRAY
    if (n <= buf.size) {
      val slices =
        changedSlicesByLen ?: arrayOfNulls<LongArray>(33).also { changedSlicesByLen = it }
      val slice =
        if (n < slices.size) {
          slices[n] ?: LongArray(n).also { slices[n] = it }
        } else {
          LongArray(n)
        }
      System.arraycopy(buf, 0, slice, 0, n)
      invalidateNodes(handle, slice, isStructuralPatch = false)
      return slice
    }
    // `nativeApply*Into` already mutated state and reconciled the tree; grow the scratch buffer
    // for subsequent turns and drain the overflow tail natively so all changed child handles are
    // invalidated without re-running the write against already-updated state.
    scratchChangedBuf = LongArray(maxOf(n, buf.size * 2))
    val all = drainChangedWithOverflow(handle, buf)
    invalidateNodes(handle, all, isStructuralPatch = false)
    return all
  }

  internal fun applyStateFloatRaw(
    handle: Long,
    key: String,
    value: Double,
    scratch: LongArray,
  ): LongArray {
    try {
      val n = nativeApplyStateFloatInto(handle, key, value, scratch)
      return copyChangedSlice(handle, scratch, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  internal fun applyStateBooleanRaw(
    handle: Long,
    key: String,
    value: Boolean,
    scratch: LongArray,
  ): LongArray {
    try {
      val n = nativeApplyStateBooleanInto(handle, key, value, scratch)
      return copyChangedSlice(handle, scratch, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  internal fun applyStateStringRaw(
    handle: Long,
    key: String,
    value: String,
    scratch: LongArray,
  ): LongArray {
    try {
      val n = nativeApplyStateStringInto(handle, key, value, scratch)
      return copyChangedSlice(handle, scratch, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  internal fun applyDataUpdatePairsRaw(
    handle: Long,
    pairs: Array<String>,
    scratch: LongArray,
  ): LongArray {
    if (pairs.isEmpty()) return EMPTY_LONG_ARRAY
    try {
      if (pairs.size == 2) {
        val n = nativeApplyStateStringInto(handle, pairs[0], pairs[1], scratch)
        return copyChangedSlice(handle, scratch, n)
      }
      if (pairs.size <= 32) {
        val n = nativeApplyDataUpdateInto(handle, pairs, scratch)
        return copyChangedSlice(handle, scratch, n)
      }
      return nativeApplyDataUpdate(handle, pairs) ?: EMPTY_LONG_ARRAY
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  internal fun applyChangedKeysRaw(handle: Long, keys: Array<String>): LongArray {
    if (keys.isEmpty()) return EMPTY_LONG_ARRAY
    try {
      return nativeApplyChangedKeys(handle, keys) ?: EMPTY_LONG_ARRAY
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Applies a batch of state changes to the native tree and invalidates the nodes it changed.
   *
   * The native side evaluates the bindings that read any of [updates], patches the affected nodes
   * copy-on-write under the same generation, and reports their handles. Only those nodes'
   * [versionOf] states are bumped, so only their composables recompose. Returns the changed
   * handles, sorted.
   */
  fun applyDataUpdate(updates: Map<String, String>): LongArray {
    if (updates.isEmpty()) return EMPTY_LONG_ARRAY
    val flat = flattenToKeyValueArray(updates)
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyDataUpdatePairsRaw(getRawHandle(), flat, sink.bgScratchBuf)
      }
      if (flat.size == 2) {
        if (sink.onStateString(flat[0], flat[1])) return EMPTY_LONG_ARRAY
      } else if (sink.onDataUpdatePairs(flat, copyPairs = false)) {
        return EMPTY_LONG_ARRAY
      }
    }
    return applyDataUpdatePairsInternal(flat)
  }

  /**
   * Applies a flat `[k0, v0, k1, v1, ...]` key-value array of state changes without allocating a
   * [Map] or a new `LongArray` over JNI when the changed handle count fits in the scratch buffer.
   */
  fun applyDataUpdatePairs(pairs: Array<String>): LongArray {
    if (pairs.isEmpty()) return EMPTY_LONG_ARRAY
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyDataUpdatePairsRaw(getRawHandle(), pairs, sink.bgScratchBuf)
      }
      if (pairs.size == 2) {
        if (sink.onStateString(pairs[0], pairs[1])) return EMPTY_LONG_ARRAY
      } else if (sink.onDataUpdatePairs(pairs, copyPairs = true)) {
        return EMPTY_LONG_ARRAY
      }
    }
    return applyDataUpdatePairsInternal(pairs)
  }

  private fun applyDataUpdatePairsInternal(pairs: Array<String>): LongArray {
    val handle = getRawHandle()
    try {
      if (pairs.size <= 32) {
        val buf = obtainScratchChangedBuf()
        val n = nativeApplyDataUpdateInto(handle, pairs, buf)
        return finalizeChangedSlice(handle, buf, n)
      }
      val changed = nativeApplyDataUpdate(handle, pairs) ?: EMPTY_LONG_ARRAY
      invalidateNodes(handle, changed, isStructuralPatch = false)
      return changed
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Writes a single numeric state value (`Double`) directly into the native `StateStore`'s
   * `EvaluatedValue` table and reconciles bound nodes without Kotlin string formatting or JNI array
   * allocation.
   */
  fun applyStateFloat(key: String, value: Double): LongArray {
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyStateFloatRaw(getRawHandle(), key, value, sink.bgScratchBuf)
      }
      if (sink.onStateFloat(key, value)) return EMPTY_LONG_ARRAY
    }
    val handle = getRawHandle()
    try {
      val buf = obtainScratchChangedBuf()
      val n = nativeApplyStateFloatInto(handle, key, value, buf)
      return finalizeChangedSlice(handle, buf, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Convenience overload of [applyStateFloat] for `Float`. */
  fun applyStateFloat(key: String, value: Float): LongArray = applyStateFloat(key, value.toDouble())

  /**
   * Writes a single boolean state value directly into the native `StateStore`'s `EvaluatedValue`
   * table and reconciles bound nodes without JNI array allocation.
   */
  fun applyStateBoolean(key: String, value: Boolean): LongArray {
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyStateBooleanRaw(getRawHandle(), key, value, sink.bgScratchBuf)
      }
      if (sink.onStateBoolean(key, value)) return EMPTY_LONG_ARRAY
    }
    val handle = getRawHandle()
    try {
      val buf = obtainScratchChangedBuf()
      val n = nativeApplyStateBooleanInto(handle, key, value, buf)
      return finalizeChangedSlice(handle, buf, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Writes a single string state value into the native `StateStore` and reconciles bound nodes
   * without JNI array allocation.
   */
  fun applyStateString(key: String, value: String): LongArray {
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyStateStringRaw(getRawHandle(), key, value, sink.bgScratchBuf)
      }
      if (sink.onStateString(key, value)) return EMPTY_LONG_ARRAY
    }
    val handle = getRawHandle()
    try {
      val buf = obtainScratchChangedBuf()
      val n = nativeApplyStateStringInto(handle, key, value, buf)
      return finalizeChangedSlice(handle, buf, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  internal fun appendStateStringRaw(
    handle: Long,
    key: String,
    chunk: String,
    scratch: LongArray,
  ): LongArray {
    try {
      val n = nativeAppendStateStringInto(handle, key, chunk, scratch)
      return copyChangedSlice(handle, scratch, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Appends [chunk] onto [key] in place inside the native `StateStore` and reconciles bound nodes
   * without transferring the full growing string across JNI.
   */
  fun appendStateString(key: String, chunk: String): LongArray {
    if (chunk.isEmpty()) return EMPTY_LONG_ARRAY
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return appendStateStringRaw(getRawHandle(), key, chunk, sink.bgScratchBuf)
      }
      if (sink.onStateMutation(false) { v -> v.appendStateString(key, chunk) }) {
        return EMPTY_LONG_ARRAY
      }
    }
    val handle = getRawHandle()
    try {
      val buf = obtainScratchChangedBuf()
      val n = nativeAppendStateStringInto(handle, key, chunk, buf)
      return finalizeChangedSlice(handle, buf, n)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Reconciles the native tree with [keys] that already changed in the state store -- the keys
   * [StateStore.pollChangedKeys] returns -- and invalidates the nodes it changed. Nothing is
   * written: unlike [applyDataUpdate], a change's value never round-trips through Kotlin, so a
   * structured (list/object) value is never serialized just to be handed back. Evaluates on the
   * calling background thread and hops to `Dispatchers.Main` only to bump `nodeVersions`.
   */
  internal suspend fun applyChangedKeysFromBackground(keys: Collection<String>): LongArray {
    if (keys.isEmpty()) return EMPTY_LONG_ARRAY
    val handle = getRawHandle()
    val hasTreePatches = "_aether_tree_patches" in keys
    val generationBefore: Int
    val changed: LongArray
    val generationChanged: Boolean
    try {
      generationBefore = if (hasTreePatches) UpbTreeBridge.nativeTreeGeneration(handle) else 0
      if (hasTreePatches) {
        syncRepeaterWindow()
        syncNativeAssetScope(handle)
      }
      changed = nativeApplyChangedKeys(handle, keys.toTypedArray()) ?: EMPTY_LONG_ARRAY
      if (hasTreePatches) {
        TokenResolver.syncGeneration()
      }
      generationChanged =
        hasTreePatches && UpbTreeBridge.nativeTreeGeneration(handle) != generationBefore
    } finally {
      JniSafe.reachabilityFence(this)
    }
    if (generationChanged || changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        if (generationChanged) {
          registerViewportHandle(handle)
          _cachedNodeProtos?.clear()
          _cachedTypedStateBindings?.clear()
          _cachedNodeActions?.clear()
          clearUpbTreeNodeCaches()
          onGenerationChanged()
        } else {
          invalidateNodes(handle, changed, isStructuralPatch = hasTreePatches)
        }
      }
    }
    return changed
  }

  /**
   * Makes [dark] the core's active color scheme and restyles the mounted tree for it: every style
   * (shared, and a node's own) re-bakes its theme-varying color tokens, and only the nodes that use
   * one are invalidated (no re-fetch, no re-merge, no layout). Restyles on the calling background
   * thread and hops to `Dispatchers.Main` only to bump `nodeVersions`. Call when the host's scheme
   * changes (and once after mount); it walks the tree, and invalidates nothing when no node's
   * resolved paint moved.
   */
  internal suspend fun applyColorSchemeFromBackground(dark: Boolean): LongArray {
    darkSchemeState.value = dark
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    val changed =
      try {
        nativeApplyColorScheme(handle, dark) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
      }
    if (changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        paintEpoch++
        _paintEpochState?.intValue = paintEpoch
        annotatedTextSlots?.let { java.util.Arrays.fill(it, null) }
        _leanPaintSlots?.let { java.util.Arrays.fill(it, null) }
        _leanBorderSlots?.let { java.util.Arrays.fill(it, null) }
        invalidateNodes(handle, changed, isStructuralPatch = false)
      }
    }
    return changed
  }

  /**
   * Synchronously restyles the mounted tree for [dark] on the calling (main) thread so nodes read
   * the active color scheme's tokens in the same composition pass.
   */
  internal fun applyColorSchemeSync(dark: Boolean): LongArray {
    darkSchemeState.value = dark
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    val changed =
      try {
        nativeApplyColorScheme(handle, dark) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
      }
    if (changed.isNotEmpty()) {
      paintEpoch++
      _paintEpochState?.intValue = paintEpoch
      annotatedTextSlots?.let { java.util.Arrays.fill(it, null) }
      _leanPaintSlots?.let { java.util.Arrays.fill(it, null) }
      _leanBorderSlots?.let { java.util.Arrays.fill(it, null) }
      invalidateNodes(handle, changed, isStructuralPatch = false)
    }
    return changed
  }

  /**
   * Turns the core's high contrast on or off ([high]) and restyles the mounted tree for it, exactly
   * like [applyColorSchemeFromBackground]: every style re-bakes its color tokens against the
   * `<key>.hc` / `<key>.hc.dark` values, and only the nodes whose resolved paint moved are
   * invalidated. Mirrors the flag into [TokenResolver.highContrast] (host-level colors such as the
   * `Theme {}` scheme). Call when the host's contrast changes (and once after mount).
   */
  /**
   * Makes this viewport's root inherit the CSS-inherited text properties (color, font, ...) in
   * effect for the children of [node] in [parent], as a lazy view's content inherits from the lazy
   * view on the web. Call it when mounting a lazy view's layout here, before applying the layout;
   * every tree this viewport publishes afterwards inherits it.
   */
  internal fun inheritTextFrom(parent: AetherHostState, node: UpbNode): LongArray {
    val handle = getRawHandleOrZero()
    val parentHandle = parent.getRawHandleOrZero()
    if (handle == 0L || parentHandle == 0L || !node.isValid) return EMPTY_LONG_ARRAY
    val changed =
      try {
        nativeInheritTextFrom(handle, parentHandle, node.handle) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
        JniSafe.reachabilityFence(parent)
      }
    if (changed.isNotEmpty()) {
      annotatedTextSlots?.fill(null)
      _leanPaintSlots?.fill(null)
      _leanBorderSlots?.fill(null)
      synchronized(this) {
        paintEpoch++
        _paintEpochState?.intValue = paintEpoch
      }
      invalidateNodes(handle, changed, isStructuralPatch = false)
    }
    return changed
  }

  internal suspend fun applyContrastFromBackground(high: Boolean): LongArray {
    val handle = getRawHandleOrZero()
    if (handle == 0L) return EMPTY_LONG_ARRAY
    TokenResolver.setHighContrast(high)
    val changed =
      try {
        nativeApplyContrast(handle, high) ?: EMPTY_LONG_ARRAY
      } finally {
        JniSafe.reachabilityFence(this)
      }
    if (changed.isNotEmpty()) {
      kotlinx.coroutines.withContext(Dispatchers.Main) {
        paintEpoch++
        _paintEpochState?.intValue = paintEpoch
        annotatedTextSlots?.let { java.util.Arrays.fill(it, null) }
        _leanPaintSlots?.let { java.util.Arrays.fill(it, null) }
        _leanBorderSlots?.let { java.util.Arrays.fill(it, null) }
        invalidateNodes(handle, changed, isStructuralPatch = false)
      }
    }
    return changed
  }

  /**
   * Whether [applyChangedKeys] for [keys] is cheap enough for the main thread: no key feeds a
   * repeater and the keys touch a bounded number of bindings. Never blocks (a contended native
   * binding table answers `false`), so callers fall back to [applyChangedKeysFromBackground].
   */
  fun canApplyKeysInline(keys: Collection<String>): Boolean {
    if (keys.isEmpty()) return true
    val handle = getRawHandleOrZero()
    if (handle == 0L) return false
    try {
      return nativeCanApplyKeysInline(handle, keys.toTypedArray())
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** [applyChangedKeysFromBackground] on the calling (main) thread. */
  fun applyChangedKeys(keys: Collection<String>): LongArray {
    if (keys.isEmpty()) return EMPTY_LONG_ARRAY
    val keyArray = keys.toTypedArray()
    val sink = flatScreenUpdateSink
    if (sink != null) {
      if (sink.isExecutingBgBatch) {
        return applyChangedKeysRaw(getRawHandle(), keyArray)
      }
      if (sink.onChangedKeys(keyArray)) return EMPTY_LONG_ARRAY
    }
    val handle = getRawHandle()
    val hasTreePatches = "_aether_tree_patches" in keys
    try {
      val generationBefore = if (hasTreePatches) UpbTreeBridge.nativeTreeGeneration(handle) else 0
      if (hasTreePatches) {
        syncRepeaterWindow()
        syncNativeAssetScope(handle)
      }
      val changed = nativeApplyChangedKeys(handle, keyArray) ?: EMPTY_LONG_ARRAY
      if (hasTreePatches) {
        TokenResolver.syncGeneration()
      }
      if (hasTreePatches && UpbTreeBridge.nativeTreeGeneration(handle) != generationBefore) {
        registerViewportHandle(handle)
        _cachedNodeProtos?.clear()
        _cachedTypedStateBindings?.clear()
        _cachedNodeActions?.clear()
        clearUpbTreeNodeCaches()
        onGenerationChanged()
      } else {
        invalidateNodes(handle, changed, isStructuralPatch = hasTreePatches)
      }
      return changed
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Retrieves the current page title natively. */
  fun getTitle(): String {
    val handle = getRawHandle()
    try {
      return nativeGetTitle(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  @Volatile private var cachedScriptModule: String? = null

  internal fun invalidateCachedScriptModule() {
    cachedScriptModule = null
  }

  /**
   * Retrieves the active JS script module content natively, cached across the layout generation.
   */
  fun getScriptModule(): String {
    cachedScriptModule?.let {
      return it
    }
    val handle = getRawHandle()
    val module =
      try {
        nativeGetScriptModule(handle)
      } finally {
        JniSafe.reachabilityFence(this)
      }
    cachedScriptModule = module
    return module
  }

  /**
   * Returns true if the active screen carries a non-empty companion JS script module. False once
   * the viewport is closed: callers on background dispatchers check the handle first, but the
   * viewport can close between that check and this read.
   */
  internal fun hasScriptModule(): Boolean =
    try {
      getScriptModule().isNotEmpty()
    } catch (e: IllegalStateException) {
      if (closed) false else throw e
    }

  /**
   * Whether the screen this viewport shows has lifecycle scopes (STATE_SEMANTICS.md §11.1). False
   * once the viewport is closed.
   */
  internal fun lifecycleHasScopes(): Boolean {
    val handle = nativeHandle
    if (handle == 0L) return false
    try {
      return nativeLifecycleHasScopes(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Runs one pass of the screen's lifecycle scopes against [stateStore] and returns the transitions
   * it made with their actions (`core/src/lifecycle.rs`), or null when no guard moved. Decode with
   * [LifecycleScopes.decode].
   */
  internal fun lifecyclePass(stateStore: StateStore): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeLifecyclePass(handle, stateStore.getRawHandle())
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /**
   * The screen is leaving: the live scopes' teardowns, deepest first, or null when there are none.
   * Every scope counts as unmounted afterwards.
   */
  internal fun lifecycleLeave(): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeLifecycleLeave(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Whether the screen this viewport shows has MCP App embeds (`UIScreen.mcp_app_embeds`,
   * `core/src/mcp_apps.rs`). False once the viewport is closed.
   */
  internal fun mcpAppHasEmbeds(): Boolean {
    val handle = nativeHandle
    if (handle == 0L) return false
    try {
      return nativeMcpAppHasEmbeds(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Whether the screen this viewport shows declares agent tools (`UIScreen.agent_tools`). */
  internal fun agentToolsHasTools(): Boolean {
    val handle = nativeHandle
    if (handle == 0L) return false
    try {
      return nativeAgentToolsHasTools(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** The screen's tool catalog (JSON array) with availability evaluated against [stateStore]. */
  internal fun agentToolsCatalog(stateStore: StateStore): String {
    val handle = nativeHandle
    if (handle == 0L) return "[]"
    try {
      return nativeAgentToolsCatalog(handle, stateStore.getRawHandle()) ?: "[]"
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** The catalog in cursor form; decode with `AgentToolCodec.decodeCatalog`. */
  internal fun agentToolsCatalogEncoded(stateStore: StateStore): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeAgentToolsCatalogEncoded(handle, stateStore.getRawHandle())
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** Prepares an agent's call of tool [name]; decode with `AgentToolCodec.decodeInvocation`. */
  internal fun agentToolPrepareInvocation(
    name: String,
    argsJson: String,
    stateStore: StateStore,
  ): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeAgentToolPrepareInvocation(handle, name, argsJson, stateStore.getRawHandle())
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** Tool [name]'s result once its action ran, with `$event` [eventJson]; "" for none. */
  internal fun agentToolEvaluateResult(
    name: String,
    eventJson: String,
    stateStore: StateStore,
  ): String {
    val handle = nativeHandle
    if (handle == 0L) return ""
    try {
      return nativeAgentToolEvaluateResult(handle, name, eventJson, stateStore.getRawHandle())
        .orEmpty()
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** The submission of form-linked tool [name]; decode with `AgentToolCodec.decodeSubmission`. */
  internal fun agentToolSubmission(
    name: String,
    eventJson: String,
    stateStore: StateStore,
  ): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeAgentToolSubmission(handle, name, eventJson, stateStore.getRawHandle())
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** The screen's embeds; decode with [McpAppCodec.decodeEmbeds]. */
  internal fun mcpAppEmbeds(): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeMcpAppEmbeds(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Embed [embedId]'s current `ui://` URI evaluated against [stateStore]; "" when it has none. */
  internal fun mcpAppUri(embedId: String, stateStore: StateStore): String {
    val handle = nativeHandle
    if (handle == 0L) return ""
    try {
      return nativeMcpAppUri(handle, embedId, stateStore.getRawHandle()).orEmpty()
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /**
   * Embed [embedId]'s action for [trigger], with `$event` ([eventJson]) bound in its row scope;
   * decode with [McpAppCodec.decodeActions].
   */
  internal fun mcpAppActions(embedId: String, trigger: String, eventJson: String): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeMcpAppActions(handle, embedId, trigger, eventJson)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Embed [embedId]'s web view starts a new document: its bridge session starts over. Returns the
   * `ui/resource-teardown` request to post to the old document first, or "".
   */
  internal fun mcpAppResetSession(embedId: String): String {
    val handle = nativeHandle
    if (handle == 0L) return ""
    try {
      return nativeMcpAppResetSession(handle, embedId).orEmpty()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Handles one JSON-RPC [message] from embed [embedId]'s app; decode with
   * [McpAppCodec.decodeOutcome].
   */
  internal fun mcpAppHandleMessage(
    embedId: String,
    message: String,
    theme: String,
    clientVersion: String,
  ): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeMcpAppHandleMessage(handle, embedId, message, theme, clientVersion)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** The JSON-RPC reply to a `tools/call` ([toolCallId]) whose actions ran. */
  internal fun mcpAppCompleteToolCall(
    embedId: String,
    stateStore: StateStore,
    toolCallId: String,
    eventJson: String,
  ): String {
    val handle = nativeHandle
    if (handle == 0L) return ""
    try {
      return nativeMcpAppCompleteToolCall(
          handle,
          embedId,
          stateStore.getRawHandle(),
          toolCallId,
          eventJson,
        )
        .orEmpty()
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /**
   * The notifications embed [embedId]'s ready app has not seen yet; decode with
   * [McpAppCodec.decodeMessages].
   */
  internal fun mcpAppPendingNotifications(
    embedId: String,
    stateStore: StateStore,
    theme: String,
  ): ByteArray? {
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      return nativeMcpAppPendingNotifications(handle, embedId, stateStore.getRawHandle(), theme)
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(stateStore)
    }
  }

  /** Negotiated `accept` query token (`"aether"`, `"html"`, or `"aether,html"`) for [embedId]. */
  internal fun mcpAppAccept(embedId: String): String {
    val handle = nativeHandle
    if (handle == 0L) return ""
    try {
      return nativeMcpAppAccept(handle, embedId).orEmpty()
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Initializes [guestStore] as an isolated child store for native `.pb` embed [embedId]. */
  internal fun mcpAppInitGuestStore(
    embedId: String,
    parentStore: StateStore,
    guestStore: StateStore,
    namespace: String,
    theme: String,
    trusted: Boolean,
    connectDomains: List<String>,
  ) {
    val handle = nativeHandle
    if (handle == 0L) return
    try {
      nativeMcpAppInitGuestStore(
        handle,
        embedId,
        parentStore.getRawHandle(),
        guestStore.getRawHandle(),
        namespace,
        theme,
        trusted,
        connectDomains.toTypedArray(),
      )
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(parentStore)
      JniSafe.reachabilityFence(guestStore)
    }
  }

  /** Synchronizes `mcp.*` keys onto [guestStore] when parent state or [theme] changed. */
  internal fun mcpAppSyncGuestStore(
    embedId: String,
    parentStore: StateStore,
    guestStore: StateStore,
    theme: String,
  ): Boolean {
    val handle = nativeHandle
    if (handle == 0L) return false
    try {
      return nativeMcpAppSyncGuestStore(
        handle,
        embedId,
        parentStore.getRawHandle(),
        guestStore.getRawHandle(),
        theme,
      )
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(parentStore)
      JniSafe.reachabilityFence(guestStore)
    }
  }

  internal var _runtimeScope: ViewportRuntimeScope? = null
  val runtimeScope: ViewportRuntimeScope
    get() =
      _runtimeScope
        ?: synchronized(this) {
          _runtimeScope ?: ViewportRuntimeScope().also { _runtimeScope = it }
        }

  @Volatile internal var cachedEngine: AotEngine? = null
  @Volatile internal var stateStoreChangedWakeup: (() -> Unit)? = null

  /** Obtains or lazily creates the single [AotEngine] instance owned by this viewport. */
  fun getOrCreateEngine(stateStore: StateStore, layoutCache: LayoutCache? = null): AotEngine {
    val current = cachedEngine
    if (current != null) return current
    synchronized(this) {
      val existing = cachedEngine
      if (existing != null) return existing
      val engine = AotEngine(stateStore, layoutCache)
      cachedEngine = engine
      return engine
    }
  }

  /** Destroys the viewport's [AotEngine] if one was created. */
  fun destroyEngine() {
    synchronized(this) {
      cachedEngine?.destroy()
      cachedEngine = null
    }
  }

  /**
   * Creates a lightweight snapshot viewport handle that retains the current `Arc<UpbNodeTree>`
   * (`O(1)` reference count increment, zero UPB arena copy) and registers it as the owner of that
   * tree generation.
   *
   * Used by `AnimatedContent` screen transitions so the outgoing screen can continue reading its
   * nodes after the live [AetherHostState] installs the incoming screen's layout. Release with
   * [destroySnapshotHandle] when the outgoing screen leaves composition.
   */
  internal fun snapshotRenderTree(): Long {
    val handle = nativeHandle
    if (handle == 0L) return 0L
    return try {
      val snapshotHandle = nativeSnapshotRenderTree(handle)
      if (snapshotHandle != 0L) {
        registerSnapshotViewportHandle(snapshotHandle)
      }
      snapshotHandle
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Closes the viewport. Idempotent.
   *
   * Everything on the Kotlin side happens before this returns -- the viewport is marked closed, its
   * scopes cancelled, its caches cleared, its handle registrations dropped and its handle zeroed --
   * so nothing can reach the native viewport afterwards. The native work (destroying the cached
   * engine, then the native viewport, which takes its arena and binding maps under their locks and
   * drops its listeners' global references and its reference to the state store) runs on
   * [NativeReaper]'s thread, because a screen teardown calls this on the UI thread. A stale copy of
   * the handle elsewhere is generation-tagged and resolves to nothing.
   */
  override fun close() {
    val engine: AotEngine?
    val handle: Long
    synchronized(this) {
      // Cancelled before the handle goes, and unconditionally: a second close
      // must still leave the scope dead, and no queued main-thread work should
      // get to run against a viewport whose native side is being torn down.
      closed = true
      nativeInitDeferred = false
      flatScreenUpdateSink = null
      // A closed viewport reports no more edits, including from an update already in flight.
      primaryNodeChangeListener = null
      extraNodeChangeListeners?.clear()
      // Its visibility-group candidates leave without events (STATE_SEMANTICS.md §15).
      VisibilityGroups.removeViewport(System.identityHashCode(this))
      _uiScope?.cancel()
      _runtimeScope?.close()
      engine = cachedEngine
      cachedEngine = null
      cachedScriptModule = null
      annotatedTextSlots?.let { java.util.Arrays.fill(it, null) }
      _flexItemModifierSlots?.let { java.util.Arrays.fill(it, null) }
      _leanPaintSlots?.let { java.util.Arrays.fill(it, null) }
      _leanBorderSlots?.let { java.util.Arrays.fill(it, null) }
      _cachedNodeProtos?.clear()
      _cachedTypedStateBindings?.clear()
      _cachedNodeActions?.clear()
      nodeVersions?.clear()
      nodeEditStamps?.clear()
      nodeLayoutStamps?.clear()
      handle = nativeHandle
      if (handle != 0L) {
        // Drop the process-global registration before releasing the handle.
        // `UpbNode.resolveVp()` falls back to the last registered viewport, and
        // nothing used to clear it -- so after close, a composable that was
        // still holding a node handle read from whatever viewport happened to
        // be registered, which before the handle migration meant freed memory.
        unregisterViewportHandle(handle)
        nativeHandle = 0L
      }
    }
    if (engine != null || handle != 0L) {
      NativeReaper.release {
        engine?.destroy()
        if (handle != 0L) nativeDestroy(handle)
      }
    }
  }

  // No finalizer. Finalizers are deprecated for removal, cost every instance
  // a trip through the finalizer queue whether or not they are needed, cannot
  // be cancelled once close() has already run, and stall WeakReference reads
  // long enough to drop frames. A native peer's lifetime is managed by
  // close(), not by the garbage collector.
  //
  // The corollary is that a viewport that is never closed leaks its arena with
  // nothing to rescue it. That is the intended trade, and it is why
  // `AetherHost` disposes what it owns from a DisposableEffect rather
  // than leaving it to collection.

  companion object {
    /** Releases a snapshot viewport handle created by [snapshotRenderTree]. */
    internal fun destroySnapshotHandle(snapshotHandle: Long) {
      if (snapshotHandle == 0L) return
      unregisterViewportHandle(snapshotHandle)
      nativeDestroy(snapshotHandle)
    }

    // Plain native: allocates the viewport and claims a table slot.
    @JvmStatic @Keep private external fun nativeCreate(): Long

    // Plain native: dropping the viewport can run the destructor of the state
    // store it references, which releases that store's listener GlobalRefs,
    // and DeleteGlobalRef is a JNI call -- which a @CriticalNative, having no
    // JNIEnv and never leaving native state, may not make.
    @JvmStatic @Keep private external fun nativeDestroy(handle: Long)

    // Plain native: clones the viewport's Arc<UpbNodeTree> into a new table slot.
    @JvmStatic @Keep private external fun nativeSnapshotRenderTree(handle: Long): Long

    // Plain native. Resolving the two handles is itself lock-free --
    // HandleTable::with is a bounds check and a few atomic loads over an
    // ArcSwapOption, which is exactly why the generated accessors can be
    // critical. The reason this one cannot be even fast is what happens after:
    // storing the new Arc releases whatever Arc was previously in the slot, and
    // that can be the last reference, so the whole StateStore destructor runs
    // here. That destructor releases its listeners' GlobalRefs, and
    // DeleteGlobalRef is a JNI call, which neither a critical native nor a
    // fast one is in a position to make safely.
    @JvmStatic @Keep private external fun nativeSetStateStore(handle: Long, stateStoreHandle: Long)

    // Plain native: stores one integer on the viewport.
    @JvmStatic @Keep private external fun nativeSetNativeAssetScope(handle: Long, scope: Long)

    // Plain native: parses up to SECURITY_MAX_LAYOUT_PROTO_BYTES and rebuilds
    // the whole node tree. @FastNative blocked the GC for that entire pass.
    @JvmStatic
    @Keep
    external fun nativeApplySerializedLayout(
      layoutBytes: ByteArray,
      viewportHandle: Long,
      stateStoreHandle: Long,
    )

    // Plain native, all three: they take the viewport's lifecycle mutex, and a pass evaluates every
    // scope guard against the store and allocates the returned byte[]
    // (`core/src/lifecycle.rs`).
    @JvmStatic
    @Keep
    private external fun nativeLifecyclePass(handle: Long, stateStoreHandle: Long): ByteArray?

    @JvmStatic @Keep private external fun nativeLifecycleLeave(handle: Long): ByteArray?

    @JvmStatic @Keep private external fun nativeLifecycleHasScopes(handle: Long): Boolean

    /** `mcp_apps::validate_resolution`; decode with [McpAppCodec.decodeResolution]. */
    internal fun mcpAppValidateResolution(
      body: String,
      status: Int,
      baseUrl: String,
      fromHostFunction: Boolean,
    ): ByteArray? = nativeMcpAppValidateResolution(body, status, baseUrl, fromHostFunction)

    /** `mcp_apps::resolve_request_url`: the resolver URL, or "" when [baseUrl] is not http(s). */
    internal fun mcpAppResolveRequestUrl(baseUrl: String, uri: String, server: String): String =
      nativeMcpAppResolveRequestUrl(baseUrl, uri, server).orEmpty()

    /**
     * `mcp_apps::mcp_app_resolve_request_url_with_accept`: resolver URL with `accept` negotiation.
     */
    internal fun mcpAppResolveRequestUrlWithAccept(
      baseUrl: String,
      uri: String,
      server: String,
      accept: String,
    ): String = nativeMcpAppResolveRequestUrlWithAccept(baseUrl, uri, server, accept).orEmpty()

    /** `mcp_apps::mcp_app_validate_resolution_with_accept`: extended resolution check. */
    internal fun mcpAppValidateResolutionWithAccept(
      body: String,
      status: Int,
      baseUrl: String,
      fromHostFunction: Boolean,
      accept: String,
    ): ByteArray? =
      nativeMcpAppValidateResolutionWithAccept(body, status, baseUrl, fromHostFunction, accept)

    /** `mcp_apps::mcp_app_check_connect_url`: W3C CSP3 `connectDomains` check. */
    internal fun mcpAppCheckConnectUrl(url: String, connectDomains: List<String>): Boolean =
      nativeMcpAppCheckConnectUrl(url, connectDomains.toTypedArray())

    // Plain native, all of them: they take the viewport's MCP App mutex, evaluate CEL against the
    // store or parse JSON, and allocate the returned objects (`core/src/mcp_apps.rs`).
    @JvmStatic @Keep private external fun nativeMcpAppHasEmbeds(handle: Long): Boolean

    @JvmStatic @Keep private external fun nativeMcpAppEmbeds(handle: Long): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppUri(
      handle: Long,
      embedId: String,
      stateStoreHandle: Long,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppActions(
      handle: Long,
      embedId: String,
      trigger: String,
      eventJson: String,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppResetSession(handle: Long, embedId: String): String?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppHandleMessage(
      handle: Long,
      embedId: String,
      message: String,
      theme: String,
      clientVersion: String,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppCompleteToolCall(
      handle: Long,
      embedId: String,
      stateStoreHandle: Long,
      toolCallId: String,
      eventJson: String,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppPendingNotifications(
      handle: Long,
      embedId: String,
      stateStoreHandle: Long,
      theme: String,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppValidateResolution(
      body: String,
      status: Int,
      baseUrl: String,
      fromHostFunction: Boolean,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppResolveRequestUrl(
      baseUrl: String,
      uri: String,
      server: String,
    ): String?

    @JvmStatic @Keep private external fun nativeMcpAppAccept(handle: Long, embedId: String): String?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppResolveRequestUrlWithAccept(
      baseUrl: String,
      uri: String,
      server: String,
      accept: String,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppValidateResolutionWithAccept(
      body: String,
      status: Int,
      baseUrl: String,
      fromHostFunction: Boolean,
      accept: String,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeMcpAppCheckConnectUrl(
      url: String,
      connectDomains: Array<String>,
    ): Boolean

    @JvmStatic
    @Keep
    private external fun nativeMcpAppInitGuestStore(
      handle: Long,
      embedId: String,
      parentStoreHandle: Long,
      guestStoreHandle: Long,
      namespace: String,
      theme: String,
      trusted: Boolean,
      connectDomains: Array<String>,
    )

    @JvmStatic
    @Keep
    private external fun nativeMcpAppSyncGuestStore(
      handle: Long,
      embedId: String,
      parentStoreHandle: Long,
      guestStoreHandle: Long,
      theme: String,
    ): Boolean

    // Agent tools (`core/src/agent_tools.rs`): plain native, they take the viewport's agent-tool
    // mutex and evaluate CEL against the store.
    @JvmStatic @Keep private external fun nativeAgentToolsHasTools(handle: Long): Boolean

    @JvmStatic
    @Keep
    private external fun nativeAgentToolsCatalog(handle: Long, stateStoreHandle: Long): String?

    @JvmStatic
    @Keep
    private external fun nativeAgentToolsCatalogEncoded(
      handle: Long,
      stateStoreHandle: Long,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeAgentToolPrepareInvocation(
      handle: Long,
      name: String,
      argsJson: String,
      stateStoreHandle: Long,
    ): ByteArray?

    @JvmStatic
    @Keep
    private external fun nativeAgentToolEvaluateResult(
      handle: Long,
      name: String,
      eventJson: String,
      stateStoreHandle: Long,
    ): String?

    @JvmStatic
    @Keep
    private external fun nativeAgentToolSubmission(
      handle: Long,
      name: String,
      eventJson: String,
      stateStoreHandle: Long,
    ): ByteArray?

    /**
     * `layout_stream::layout_stream_frame_header`: the length header of a streamed layout's next
     * frame from the first bytes held (only the first 10 are read). `-1` incomplete, `-2`
     * malformed, otherwise `(headerLen shl 32) or payloadLen`.
     */
    internal fun layoutStreamFrameHeader(prefix: ByteArray): Long =
      nativeLayoutStreamFrameHeader(prefix)

    // @FastNative-safe in principle (reads at most 10 bytes), kept plain like its neighbours.
    @JvmStatic @Keep private external fun nativeLayoutStreamFrameHeader(prefix: ByteArray): Long

    // Plain native: parses the batch, mounts the patched nodes under the
    // viewport's binding locks, and allocates the returned long[]. Returns the
    // handles of the nodes it changed, sorted, or null on failure (the failure
    // is logged natively).
    @JvmStatic
    @Keep
    private external fun nativeApplyTreePatches(handle: Long, patches: ByteArray): LongArray?

    // Plain native: root_node_id is a Mutex, not a plain field, so this blocks
    // rather than reading, which is what the old "one field read" comment
    // missed.
    @JvmStatic @Keep private external fun nativeGetRootNodeId(handle: Long): String?

    // Plain native: re-serializes an arena node into a fresh byte[].
    @JvmStatic @Keep external fun nativeGetNodeProto(handle: Long, nodeId: String): ByteArray?

    // Plain native: re-serializes an arena subtree into a UIScreen envelope.
    @JvmStatic
    @Keep
    external fun nativeGetRouteEnvelope(
      handle: Long,
      nodeId: String,
      screenId: String,
      title: String,
    ): ByteArray?

    // Plain native: the active theme is a Mutex<HashMap>, so the lookup blocks
    // on the same lock that theme application holds while it rewrites the map.
    @JvmStatic @Keep private external fun nativeGetThemeVariable(handle: Long, key: String): String?

    // Plain native: marshals a String[] into a HashMap, re-evaluates the
    // bindings that read those keys and publishes a new tree revision. Returns
    // the handles of the nodes it replaced, sorted, or null on failure (the
    // failure is logged natively).
    @JvmStatic
    @Keep
    private external fun nativeApplyDataUpdate(handle: Long, dataArray: Array<String>): LongArray?

    @JvmStatic
    @Keep
    private external fun nativeApplyDataUpdateInto(
      handle: Long,
      dataArray: Array<String>,
      outHandles: LongArray,
    ): Int

    @JvmStatic
    @Keep
    private external fun nativeApplyStateFloatInto(
      handle: Long,
      key: String,
      value: Double,
      outHandles: LongArray,
    ): Int

    @JvmStatic
    @Keep
    private external fun nativeApplyStateBooleanInto(
      handle: Long,
      key: String,
      value: Boolean,
      outHandles: LongArray,
    ): Int

    @JvmStatic
    @Keep
    private external fun nativeApplyStateStringInto(
      handle: Long,
      key: String,
      value: String,
      outHandles: LongArray,
    ): Int

    @JvmStatic
    @Keep
    private external fun nativeAppendStateStringInto(
      handle: Long,
      key: String,
      chunk: String,
      outHandles: LongArray,
    ): Int

    @JvmStatic @Keep private external fun nativeTakeOverflowChangedHandles(): LongArray?

    // Plain native: re-evaluates the bindings that read the given keys (which
    // already changed in the state store; nothing is written) and publishes a
    // new tree revision. Returns the replaced handles, sorted, or null on
    // failure (logged natively).
    @JvmStatic
    @Keep
    private external fun nativeApplyChangedKeys(handle: Long, keys: Array<String>): LongArray?

    // Plain native: sets the core's color scheme and publishes a restyled tree revision. Returns
    // the handles whose paint changed, sorted, or null when the viewport is gone.
    @JvmStatic
    @Keep
    private external fun nativeApplyColorScheme(handle: Long, dark: Boolean): LongArray?

    // Plain native: turns the core's high contrast on or off and publishes a restyled tree
    // revision. Returns the handles whose paint changed, sorted, or null when the viewport is gone.
    @JvmStatic
    @Keep
    private external fun nativeApplyContrast(handle: Long, high: Boolean): LongArray?

    // Plain native: makes this viewport's root inherit the text properties in effect below a node
    // of another viewport (a lazy view's) and publishes the re-inherited tree when one is mounted.
    // Returns the handles whose style changed, or null when either viewport is gone.
    @JvmStatic
    @Keep
    private external fun nativeInheritTextFrom(
      handle: Long,
      parentHandle: Long,
      nodeHandle: Long,
    ): LongArray?

    // Plain native, but only map lookups under `try_lock`: answers whether reconciling the keys
    // is cheap enough for the UI thread (no repeater source, bounded binding fan-out). Never
    // blocks; contention answers false.
    @JvmStatic
    @Keep
    private external fun nativeCanApplyKeysInline(handle: Long, keys: Array<String>): Boolean

    // Plain native: an atomic store.
    @JvmStatic @Keep private external fun nativeSetRepeaterWindow(handle: Long, window: Int)

    // Plain native: map lookups under the binding locks.
    @JvmStatic @Keep private external fun nativeRepeaterPending(handle: Long, nodeHandle: Long): Int

    // Plain native: mounts the repeater's next items and publishes a new tree revision. Returns
    // the handles of the nodes it changed, sorted, or null when the viewport is gone.
    @JvmStatic
    @Keep
    private external fun nativeMaterializeRepeater(
      handle: Long,
      nodeHandle: Long,
      more: Int,
    ): LongArray?

    // Plain native: mounts repeater rows up to the one `targetId` names and publishes a new tree
    // revision. Returns the changed handles, sorted, or null when the viewport is gone.
    @JvmStatic
    @Keep
    private external fun nativeRevealId(handle: Long, targetId: String, lookahead: Int): LongArray?

    // Plain native: the title is a Mutex<String>, so this blocks.
    @JvmStatic @Keep private external fun nativeGetTitle(handle: Long): String

    // Plain native: clones the entire script module out of a Mutex<String> and
    // then allocates a Java String the same size, so the cost tracks the size
    // of the JS source rather than being constant.
    @JvmStatic @Keep private external fun nativeGetScriptModule(handle: Long): String

    // Plain native: a full layout derivation pass.
    @JvmStatic
    @Keep
    external fun nativePreDeriveLayout(
      targetPath: String,
      templateId: String,
      dataPayload: ByteArray,
      stateStoreHandle: Long,
      layoutCacheHandle: Long,
    )

    // Plain native: deserializes a cached tree and installs it.
    @JvmStatic
    @Keep
    external fun nativeLoadPreDerivedLayout(viewportHandle: Long, path: String): Boolean
  }
}

/**
 * Installs a serialized `LayoutResponse` (or bare `UIScreen`) as [viewportState]'s layout.
 *
 * The core parses the envelope once: it ingests inline design tokens and stylesheet, seeds the
 * store from the initial entities and state delta, and mounts the visual tree. Kotlin only
 * refreshes its per-tree caches afterwards and mirrors the token generation so the theme can
 * recompute if a bundle arrived.
 *
 * With [publishGeneration] false, the new generation is not published to Compose
 * ([AetherHostState.onGenerationChanged]): the caller does it once the screen's state is ready
 * (derivation and the lifecycle scopes' mount actions, STATE_SEMANTICS.md §11.1), so the first
 * frame of the new tree already shows that state.
 */
fun applySerializedLayout(
  layoutBytes: ByteArray,
  viewportState: AetherHostState,
  stateStore: StateStore,
  @Suppress("UNUSED_PARAMETER") layoutCache: LayoutCache? = null,
  publishGeneration: Boolean = true,
) {
  val applyStartNs = System.nanoTime()
  viewportState.recordLayoutApplyStartNs(applyStartNs)
  Log.v { "Applying layout bytes via JNI (count=${layoutBytes.size})" }

  viewportState.syncRepeaterWindow()
  val vp = viewportState.getRawHandle()
  viewportState.syncNativeAssetScope(vp)
  // The core seeds the suspenses whose sources this client loads, tagged with this viewport
  // (STATE_SEMANTICS.md §27 rule 5). Naming the owner and applying are one step: lazy views apply
  // their sub-viewports off the main thread, into the same store.
  synchronized(SuspenseSeedApplyLock) {
    if (stateStore.getState(SUSPENSE_LOADERS_KEY) != SUSPENSE_LOADERS) {
      stateStore.setState(SUSPENSE_LOADERS_KEY, SUSPENSE_LOADERS)
    }
    stateStore.setState(SUSPENSE_SEED_OWNER_KEY, vp.toString())
    AetherHostState.nativeApplySerializedLayout(layoutBytes, vp, stateStore.getRawHandle())
  }
  registerViewportHandle(vp)
  viewportState._cachedNodeProtos?.clear()
  viewportState._cachedTypedStateBindings?.clear()
  viewportState._cachedNodeActions?.clear()
  clearUpbTreeNodeCaches()
  TokenResolver.syncGeneration()
  // The slot state an `HTML_CONTENT` embed branch is guarded on, as the web SSR seeds it.
  seedMcpAppSlotState(viewportState, stateStore)

  if (UpbTreeBridge.nativeTreeRoot(vp) == 0L) {
    Log.e(
      "nativeApplySerializedLayout finished but the root node id is null. Check native logcat" +
        " (tag: AetherUX) for parsing failure details."
    )
  } else {
    // The root node id names a node in the server-authored tree, so the success case only
    // traces: logcat is readable by anything with adb.
    Log.v {
      "nativeApplySerializedLayout succeeded, parsed rootNodeId=${viewportState.getRootNodeId()}"
    }
  }
  if (publishGeneration) viewportState.onGenerationChanged()
  // The shell of a streamed layout: the rest of its response follows into this viewport
  // (STATE_SEMANTICS.md §27 rule 6).
  LayoutStreams.claim(layoutBytes)?.let { LayoutStreams.drain(it, viewportState) }
}

/** Eager background layout pre-derivation package function. */
fun preDeriveLayout(
  targetPath: String,
  templateId: String,
  dataPayload: ByteArray,
  stateStore: StateStore,
  layoutCache: LayoutCache,
) {
  AetherHostState.nativePreDeriveLayout(
    targetPath,
    templateId,
    dataPayload,
    stateStore.getRawHandle(),
    layoutCache.getRawHandle(),
  )
}

/**
 * Route warming for the declarative `UINode.prefetch_strategy` carrier (a link or button with a
 * `url`), the Android counterpart of the web runtime's `ae-prefetch` handling in `spa.ts`.
 *
 * Every warm request funnels through [warm] so that hosts and tests can observe it via [observer]
 * without a native `LayoutCache`; the pre-derivation itself is best-effort and only runs when a
 * cache is attached. Dedupe and the concurrency cap are the caller's business
 * (`LocalPrefetchCoordinator` in `AetherHost.kt`), exactly as for the action-JSON path.
 */
object RoutePrefetch {
  /** Invoked with the route path on every [warm] call, before any native work. */
  @Volatile var observer: ((path: String) -> Unit)? = null

  /**
   * Warms [path]. Returns false only when [path] is empty; a missing [layoutCache] still counts as
   * a warm request (and is reported to [observer]) because the intent was expressed.
   */
  fun warm(path: String, stateStore: StateStore, layoutCache: LayoutCache?): Boolean {
    if (path.isEmpty()) return false
    observer?.invoke(path)
    if (layoutCache != null) {
      try {
        preDeriveLayout(path, path, ByteArray(0), stateStore, layoutCache)
      } catch (e: Exception) {
        // Same posture as `runPrefetch` in AetherHost.kt: a route the engine has not
        // registered is worth one warning, not a crash. The route itself is server-authored,
        // so the warning names the failure and only the trace names the route.
        Log.v { "Failed to warm route '$path': ${e.message}" }
        Log.w("Failed to warm a prefetch route: ${e.message}")
      }
    }
    return true
  }
}

/** Eager background layout loading package function. */
fun loadPreDerivedLayout(viewportState: AetherHostState, path: String): Boolean {
  val hit = AetherHostState.nativeLoadPreDerivedLayout(viewportState.getRawHandle(), path)
  if (hit) {
    viewportState.invalidateCachedScriptModule()
  }
  return hit
}
