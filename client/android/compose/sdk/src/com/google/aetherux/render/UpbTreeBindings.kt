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

package com.google.aetherux.render

/**
 * Per-node caches for structured sub-messages (`Action`, `StateBinding` `Expr`s) decoded from UPB
 * via compact binary cursors.
 *
 * Anything reading a single field should call the generated accessor instead: that reads straight
 * out of arena memory.
 */
private val fallbackNodeActionsCache = android.util.LruCache<Long, List<ClientAction>>(512)
private val cachedStateBindingsMap = android.util.LruCache<Long, Map<String, ClientExpr>>(512)

internal const val TEXT_CACHE_MASK = 2047

/** [rev] is the native coalesced-text stamp for [coalescedTextCache] entries, `0` otherwise. */
internal class TextCacheEntry(val handle: Long, val text: String?, val rev: Long = 0L)

internal val textValueCache = arrayOfNulls<TextCacheEntry>(TEXT_CACHE_MASK + 1)
internal val coalescedTextCache = arrayOfNulls<TextCacheEntry>(TEXT_CACHE_MASK + 1)
internal val customTypeCache = arrayOfNulls<TextCacheEntry>(TEXT_CACHE_MASK + 1)
internal val urlValueCache = arrayOfNulls<TextCacheEntry>(TEXT_CACHE_MASK + 1)
private val crossSwapStringInternTable = arrayOfNulls<String>(1024)

internal fun internShortString(s: String): String {
  val len = s.length
  if (len == 0 || len > 64) return s
  val slot = ((s.hashCode() * -1640531527) ushr 22) and 1023
  val existing = crossSwapStringInternTable[slot]
  if (existing != null && existing.length == len && existing == s) {
    return existing
  }
  crossSwapStringInternTable[slot] = s
  return s
}

/**
 * Walks the mounted tree on a background thread (`Dispatchers.IO`) and warms [textValueStr] and
 * [coalescedText] for `TEXT`, `BUTTON`, and `INPUT` nodes so first-frame main-thread composition
 * hits the per-slot JVM `String` cache instead of calling JNI `NewStringUTF`.
 */
internal fun prewarmUpbTreeTextCache(vp: Long) {
  if (vp == 0L) return
  val root = upbRoot(vp)
  if (!root.isValid) return
  val prewarmTextNodes = !PerfFlags.fastText
  fun walk(node: UpbNode) {
    if (!node.isValid) return
    val nt = node.nodeTypeVal(vp)
    if (
      (prewarmTextNodes && nt == ClientNodeType.TEXT) ||
        nt == ClientNodeType.BUTTON ||
        nt == ClientNodeType.INPUT
    ) {
      val text = node.textValueStr(vp)
      if (nt == ClientNodeType.TEXT && text == null) {
        val typoHi = node.typoHi(vp)
        if ((typoHi and TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0L) {
          node.coalescedText(vp)
        }
      }
    }
    val n = node.childCount(vp)
    for (i in 0 until n) {
      walk(node.child(vp, i))
    }
  }
  walk(root)
}

internal fun clearUpbTreeNodeCaches() {
  synchronized(fallbackNodeActionsCache) {
    if (fallbackNodeActionsCache.size() > 0) fallbackNodeActionsCache.evictAll()
  }
  synchronized(cachedStateBindingsMap) {
    if (cachedStateBindingsMap.size() > 0) cachedStateBindingsMap.evictAll()
  }
}

/**
 * Drops every cached message for one node.
 *
 * Node handles survive data updates, so a handle-keyed entry can describe a node the tree has since
 * replaced. [AetherHostState.applyDataUpdate] calls this for exactly the handles the native side
 * reports as changed.
 */
internal fun evictUpbTreeNodeCaches(vp: Long, handle: Long) {
  val idx = handle.toInt() and TEXT_CACHE_MASK
  textValueCache[idx] = null
  coalescedTextCache[idx] = null
  customTypeCache[idx] = null
  urlValueCache[idx] = null
  val key = cacheKeyFor(vp, handle)
  synchronized(fallbackNodeActionsCache) { fallbackNodeActionsCache.remove(key) }
  synchronized(cachedStateBindingsMap) { cachedStateBindingsMap.remove(key) }
}

internal fun evictUpbTreeNodeCachesBatch(vp: Long, changed: LongArray, evictBindings: Boolean) {
  for (h in changed) {
    val idx = h.toInt() and TEXT_CACHE_MASK
    textValueCache[idx] = null
    coalescedTextCache[idx] = null
    customTypeCache[idx] = null
    urlValueCache[idx] = null
  }
  synchronized(fallbackNodeActionsCache) {
    if (fallbackNodeActionsCache.size() > 0) {
      for (h in changed) {
        fallbackNodeActionsCache.remove(cacheKeyFor(vp, h))
      }
    }
  }
  if (evictBindings) {
    synchronized(cachedStateBindingsMap) {
      if (cachedStateBindingsMap.size() > 0) {
        for (h in changed) {
          cachedStateBindingsMap.remove(cacheKeyFor(vp, h))
        }
      }
    }
  }
}

/**
 * `handle` already packs `(generation << 32) | slot_index` where `generation` is minted from a
 * process-global monotonic `AtomicU32` in Rust, so `handle` alone is collision-free across all
 * viewports and generations.
 */
private fun cacheKeyFor(@Suppress("UNUSED_PARAMETER") vp: Long, handle: Long): Long = handle

private fun UpbNode.cachedActions(
  vp: Long,
  viewportState: AetherHostState? = null,
): List<ClientAction>? {
  if (!isValid || vp == 0L) return null
  viewportState?.cachedNodeProtos?.get(handle)?.let {
    return it
  }
  val key = cacheKeyFor(vp, handle)
  synchronized(fallbackNodeActionsCache) { fallbackNodeActionsCache.get(key) }
    ?.let {
      return it
    }
  val buf = UpbTreeBridge.nativeNodeActionsBuffer(vp, handle) ?: return null
  val decoded = ClientProtocolDecoder.decodeActionsBuffer(buf)
  if (decoded.isEmpty()) return null
  viewportState?.cachedNodeProtos?.put(handle, decoded)
  synchronized(fallbackNodeActionsCache) { fallbackNodeActionsCache.put(key, decoded) }
  return decoded
}

fun UpbNode.protoActionsList(vp: Long, viewportState: AetherHostState? = null): List<ClientAction> {
  if (!isValid || vp == 0L) return emptyList()
  val count = actionsCount(vp)
  if (count == 0) return emptyList()
  cachedActions(vp, viewportState)
    ?.takeIf { it.isNotEmpty() }
    ?.let {
      return it
    }
  val list = ArrayList<ClientAction>(count)
  for (i in 0 until count) {
    list.add(
      ClientAction(
        trigger = actionsTrigger(vp, i),
        scriptPayload = actionsScriptPayload(vp, i),
        debounceMs = actionsDebounceMs(vp, i),
        throttleMs = actionsThrottleMs(vp, i),
      )
    )
  }
  return list
}

fun UpbNode.findProtoAction(
  vp: Long,
  vararg triggers: String,
  viewportState: AetherHostState? = null,
): ClientAction? {
  if (!isValid || vp == 0L || triggers.isEmpty()) return null
  val cachedActions =
    viewportState?.cachedNodeProtos?.get(handle)
      ?: synchronized(fallbackNodeActionsCache) {
        fallbackNodeActionsCache.get(cacheKeyFor(vp, handle))
      }
  if (cachedActions != null) {
    if (cachedActions.isEmpty()) return null
    for (t in triggers) {
      cachedActions
        .firstOrNull { it.trigger == t }
        ?.let {
          return it
        }
    }
    return null
  }
  val count = actionsCount(vp)
  if (count == 0) return null
  var anyTriggerMatches = false
  for (i in 0 until count) {
    val trig = actionsTrigger(vp, i)
    if (triggers.any { it == trig }) {
      anyTriggerMatches = true
      break
    }
  }
  if (!anyTriggerMatches) return null
  val actions = protoActionsList(vp, viewportState)
  if (actions.isEmpty()) return null
  for (t in triggers) {
    actions
      .firstOrNull { it.trigger == t }
      ?.let {
        return it
      }
  }
  return null
}

/**
 * Returns `true` if this node carries at least one action matching any of [triggers], inspecting
 * only the trigger strings via UPB without serializing or parsing the full `UINode` protobuf.
 */
fun UpbNode.hasActionTrigger(
  vp: Long,
  vararg triggers: String,
  viewportState: AetherHostState? = null,
): Boolean {
  if (!isValid || vp == 0L || triggers.isEmpty()) return false
  val cachedActions =
    viewportState?.cachedNodeProtos?.get(handle)
      ?: synchronized(fallbackNodeActionsCache) {
        fallbackNodeActionsCache.get(cacheKeyFor(vp, handle))
      }
  if (cachedActions != null) {
    if (cachedActions.isEmpty()) return false
    for (action in cachedActions) {
      val trig = action.trigger
      if (triggers.any { it == trig }) return true
    }
    return false
  }
  val count = actionsCount(vp)
  if (count == 0) return false
  for (i in 0 until count) {
    val trig = actionsTrigger(vp, i)
    if (triggers.any { it == trig }) return true
  }
  return false
}

internal const val CANVAS_ACTION_ON_APPEAR: Int = 1 shl 0
internal const val CANVAS_ACTION_ON_DISAPPEAR: Int = 1 shl 1
internal const val CANVAS_ACTION_ON_TAP: Int = 1 shl 2
internal const val CANVAS_ACTION_ON_DOUBLE_TAP: Int = 1 shl 3
internal const val CANVAS_ACTION_ON_LONG_PRESS: Int = 1 shl 4
internal const val CANVAS_ACTION_ON_DRAG_START: Int = 1 shl 5
internal const val CANVAS_ACTION_ON_DRAG_END: Int = 1 shl 6
internal const val CANVAS_ACTION_ON_DROP: Int = 1 shl 7
/** A visibility trigger (`onVisible`, `onHidden`, ...; STATE_SEMANTICS.md §11). */
internal const val CANVAS_ACTION_VISIBILITY: Int = 1 shl 8
/** `onPinchEnd` / `onRotateEnd` (STATE_SEMANTICS.md §31.4). */
internal const val CANVAS_ACTION_ON_TRANSFORM_END: Int = 1 shl 9

/**
 * Scans the node's action triggers in a single pass and returns a packed `CANVAS_ACTION_*` bitmask
 * without serializing or parsing any `UINode` or `Action` protobuf messages.
 */
internal fun UpbNode.scanCanvasActionTriggers(
  vp: Long,
  viewportState: AetherHostState? = null,
): Int {
  if (!isValid || vp == 0L) return 0
  val cachedActions =
    viewportState?.cachedNodeProtos?.get(handle)
      ?: synchronized(fallbackNodeActionsCache) {
        fallbackNodeActionsCache.get(cacheKeyFor(vp, handle))
      }
  var mask = 0
  if (cachedActions != null) {
    for (action in cachedActions) {
      mask = mask or canvasActionTriggerBit(action.trigger)
    }
    return mask
  }
  val count = actionsCount(vp)
  for (i in 0 until count) {
    mask = mask or canvasActionTriggerBit(actionsTrigger(vp, i))
  }
  return mask
}

private fun canvasActionTriggerBit(trigger: String): Int =
  when (trigger) {
    "onAppear" -> CANVAS_ACTION_ON_APPEAR
    "onDisappear" -> CANVAS_ACTION_ON_DISAPPEAR
    "onTap",
    "onPress",
    "onClick" -> CANVAS_ACTION_ON_TAP
    "onDoubleTap" -> CANVAS_ACTION_ON_DOUBLE_TAP
    "onLongPress" -> CANVAS_ACTION_ON_LONG_PRESS
    "onDragStart" -> CANVAS_ACTION_ON_DRAG_START
    "onDragEnd",
    "onSwipe",
    "onSwipeLeft",
    "onSwipeRight",
    "onSwipeUp",
    "onSwipeDown" -> CANVAS_ACTION_ON_DRAG_END
    "onDrop",
    "onDragEnter",
    "onDragOver",
    "onDragLeave" -> CANVAS_ACTION_ON_DROP
    "onVisible",
    "onHidden",
    "onVisibilityChange",
    "onDwellCancel",
    "onActive",
    "onInactive" -> CANVAS_ACTION_VISIBILITY
    "onPinchEnd",
    "onRotateEnd" -> CANVAS_ACTION_ON_TRANSFORM_END
    else -> 0
  }

/**
 * Pre-resolved canvas-level proto actions for a single node in `RenderComposeNodeInternal`.
 *
 * Replaces 8 separate `findProtoAction` calls per node (which previously crossed JNI up to 8 times
 * to allocate trigger strings before `onTap` was checked or when a node only carried non-canvas
 * actions like `onChange`).
 */
internal class ResolvedCanvasActions(
  val onAppear: ClientAction? = null,
  val onDisappear: ClientAction? = null,
  val onTap: ClientAction? = null,
  val onDoubleTap: ClientAction? = null,
  val onLongPress: ClientAction? = null,
  val onDragStart: ClientAction? = null,
  val onDragEnd: ClientAction? = null,
  val hasDrop: Boolean = false,
) {
  companion object {
    val EMPTY = ResolvedCanvasActions()
  }
}

private fun isCanvasActionTrigger(trigger: String): Boolean = canvasActionTriggerBit(trigger) != 0

internal fun UpbNode.resolveCanvasActions(
  vp: Long,
  viewportState: AetherHostState? = null,
): ResolvedCanvasActions {
  if (!isValid || vp == 0L) return ResolvedCanvasActions.EMPTY
  val cachedActions =
    viewportState?.cachedNodeProtos?.get(handle)
      ?: synchronized(fallbackNodeActionsCache) {
        fallbackNodeActionsCache.get(cacheKeyFor(vp, handle))
      }
  val actions: List<ClientAction> =
    if (cachedActions != null) {
      cachedActions
    } else {
      val count = actionsCount(vp)
      if (count == 0) return ResolvedCanvasActions.EMPTY
      var hasCanvasTrigger = false
      for (i in 0 until count) {
        if (isCanvasActionTrigger(actionsTrigger(vp, i))) {
          hasCanvasTrigger = true
          break
        }
      }
      if (!hasCanvasTrigger) return ResolvedCanvasActions.EMPTY
      protoActionsList(vp, viewportState)
    }
  if (actions.isEmpty()) return ResolvedCanvasActions.EMPTY

  var onAppear: ClientAction? = null
  var onDisappear: ClientAction? = null
  var onTap: ClientAction? = null
  var onPress: ClientAction? = null
  var onClick: ClientAction? = null
  var onDoubleTap: ClientAction? = null
  var onLongPress: ClientAction? = null
  var onDragStart: ClientAction? = null
  var onDragEnd: ClientAction? = null
  var hasDrop = false

  for (action in actions) {
    when (action.trigger) {
      "onAppear" -> if (onAppear == null) onAppear = action
      "onDisappear" -> if (onDisappear == null) onDisappear = action
      "onTap" -> if (onTap == null) onTap = action
      "onPress" -> if (onPress == null) onPress = action
      "onClick" -> if (onClick == null) onClick = action
      "onDoubleTap" -> if (onDoubleTap == null) onDoubleTap = action
      "onLongPress" -> if (onLongPress == null) onLongPress = action
      "onDragStart" -> if (onDragStart == null) onDragStart = action
      "onDragEnd",
      "onSwipe",
      "onSwipeLeft",
      "onSwipeRight",
      "onSwipeUp",
      "onSwipeDown" -> if (onDragEnd == null) onDragEnd = action
      "onDrop",
      "onDragEnter",
      "onDragOver",
      "onDragLeave" -> hasDrop = true
    }
  }

  val resolvedTap = onTap ?: onPress ?: onClick
  if (
    onAppear == null &&
      onDisappear == null &&
      resolvedTap == null &&
      onDoubleTap == null &&
      onLongPress == null &&
      onDragStart == null &&
      onDragEnd == null &&
      !hasDrop
  ) {
    return ResolvedCanvasActions.EMPTY
  }

  return ResolvedCanvasActions(
    onAppear = onAppear,
    onDisappear = onDisappear,
    onTap = resolvedTap,
    onDoubleTap = onDoubleTap,
    onLongPress = onLongPress,
    onDragStart = onDragStart,
    onDragEnd = onDragEnd,
    hasDrop = hasDrop,
  )
}

val UpbNode.typedStateBindings: Map<String, ClientExpr>
  get() {
    if (!isValid) return emptyMap()
    val vp = resolveVp()
    if (stateBindingsCount(vp) == 0) return emptyMap()
    val key = cacheKeyFor(vp, handle)
    synchronized(cachedStateBindingsMap) { cachedStateBindingsMap.get(key) }
      ?.let {
        return it
      }
    val bindings =
      ClientProtocolDecoder.decodeStateBindingsBuffer(
        UpbTreeBridge.nativeNodeStateBindingsBuffer(vp, handle)
      )
    // Every binding with an expression. `StateBinding.tier` is retired (no compiler wrote anything
    // but the TRANSIENT default), so it no longer splits bindings into a second map. A binding that
    // reads a list row's variables (`StateBinding.reads_row_scope`, set by the core; the buffer is
    // in `state_bindings` order) is left out: only the core can evaluate it, and the node carries
    // the value it applied, so `checked={item.done}` is not read as a state key named `item.done`.
    val map =
      bindings
        .withIndex()
        .filter { (i, b) -> b.hasAst() && !stateBindingsReadsRowScope(vp, i) }
        .associate { (_, b) -> b.key to b.ast }
    synchronized(cachedStateBindingsMap) { cachedStateBindingsMap.put(key, map) }
    return map
  }

val UpbNode.typedSvgElement: ClientSvgElement?
  get() {
    if (!isValid) return null
    val vp = resolveVp()
    if (nodeTypeVal(vp) != ClientNodeType.SVG) return null
    return ClientProtocolDecoder.decodeSvgElementBuffer(
      UpbTreeBridge.nativeNodeSvgElementBuffer(vp, handle)
    )
  }

fun UpbNode.animationVal(
  vp: Long,
  @Suppress("UNUSED_PARAMETER") viewportState: AetherHostState? = null,
): ClientAnimationConfig? {
  if (!isValid || vp == 0L) return null
  if ((UpbTreeBridge.nativeTreeRenderFlags(vp, handle) and RENDER_FLAG_HAS_ANIMATION) == 0L) {
    return null
  }
  return ClientAnimationConfig(
    name = animationName(vp),
    durationMs = animationDurationMs(vp),
    direction =
      AnimationDirection.forNumber(animationDirection(vp))
        ?: AnimationDirection.ANIMATION_DIRECTION_NORMAL,
    repeatCount = animationRepeatCount(vp),
    repeatMode = animationRepeatMode(vp),
    curve = animationCurve(vp),
    triggerStateKey = animationTriggerStateKey(vp),
    tracksList = animationTracksList(vp),
  )
}

val UpbNode.animation: ClientAnimationConfig?
  get() = animationVal(resolveVp())
