/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.render

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.gestures.snapping.SnapLayoutInfoProvider
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.LayoutDirection
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/**
 * Scroll view semantics shared by every client (STATE_SEMANTICS.md §13). The pure functions mirror
 * `core/src/scroll_primitives.rs`, whose vectors the tests replay. Positions are along the scroll
 * axis from the logical leading edge.
 */
internal object ScrollPrimitives {
  /** `ScrollSnapMode` numbers (layout.proto). */
  const val SNAP_NONE = 0
  const val SNAP_START = 1
  const val SNAP_CENTER = 2
  const val SNAP_END = 3

  /** `ScrollSnapDeceleration.NORMAL`: a fling decays freely, then snaps. */
  const val SNAP_DECELERATION_NORMAL = 1

  /** The scroll view triggers (§13). */
  const val TRIGGER_SCROLL = "onScroll"
  const val TRIGGER_SCROLL_START = "onScrollStart"
  const val TRIGGER_SCROLL_END = "onScrollEnd"

  fun resolveAlign(align: String, snapMode: Int): String =
    when (align) {
      "start",
      "center",
      "end",
      "nearest" -> align
      else ->
        when (snapMode) {
          SNAP_CENTER -> "center"
          SNAP_END -> "end"
          else -> "start"
        }
    }

  /** [index] clamped to `[0, count - 1]`, or -1 when there are no items. */
  fun clampIndex(index: Long, count: Int): Int =
    if (count <= 0) -1 else index.coerceIn(0L, (count - 1).toLong()).toInt()

  /**
   * How far to scroll from the current offset so the item `[itemStart, itemEnd)` (relative to the
   * viewport's leading edge) lands where [align] asks. Unclamped: the scroll bounds clamp it.
   */
  fun alignDelta(itemStart: Float, itemEnd: Float, viewport: Float, align: String): Float =
    when (align) {
      "center" -> (itemStart + itemEnd) / 2f - viewport / 2f
      "end" -> itemEnd - viewport
      "nearest" ->
        when {
          itemStart >= 0f && itemEnd <= viewport -> 0f
          itemStart < 0f || itemEnd - itemStart > viewport -> itemStart
          else -> itemEnd - viewport
        }
      else -> itemStart
    }

  /** `core/src/scroll_primitives.rs::align_offset`. */
  fun alignOffset(
    itemStart: Float,
    itemEnd: Float,
    offset: Float,
    viewport: Float,
    content: Float,
    align: String,
  ): Float {
    val target = offset + alignDelta(itemStart - offset, itemEnd - offset, viewport, align)
    return target.coerceIn(0f, maxOf(content - viewport, 0f))
  }

  /**
   * `core/src/scroll_primitives.rs::active_item`: [spans] holds `start, end` pairs in logical
   * order.
   */
  fun activeItem(spans: FloatArray, viewportStart: Float, viewportEnd: Float, snapMode: Int): Int {
    val n = spans.size / 2
    if (snapMode == SNAP_CENTER) {
      val centre = (viewportStart + viewportEnd) / 2f
      var best = -1
      var bestD = Float.POSITIVE_INFINITY
      for (i in 0 until n) {
        val s = spans[2 * i]
        val e = spans[2 * i + 1]
        if (s <= centre && centre < e) return i
        if (e <= viewportStart || s >= viewportEnd) continue
        val d = if (centre < s) s - centre else centre - e
        if (d < bestD) {
          best = i
          bestD = d
        }
      }
      return best
    }
    for (i in 0 until n) {
      if (spans[2 * i + 1] > viewportStart && spans[2 * i] < viewportEnd) return i
    }
    return -1
  }

  /**
   * `core/src/scroll_primitives.rs::scroll_link` (§13): the offset a scroll view writes to its
   * scroll-linked keys, clamped to `[0, extent]` and rounded to 0.1 dp, and its fraction of the
   * extent rounded to 4 decimals (0 when the content does not scroll).
   */
  fun scrollLink(offset: Float, viewport: Float, content: Float): Pair<Float, Float> {
    val extent = (content - viewport).coerceAtLeast(0f)
    val clamped = if (offset.isFinite()) offset.coerceIn(0f, extent) else 0f
    val progress = if (extent > 0f) clamped / extent else 0f
    return kotlin.math.round(clamped * 10f) / 10f to kotlin.math.round(progress * 10_000f) / 10_000f
  }

  /**
   * `core/src/scroll_primitives.rs::logical_scroll_position` (§13): the logical position of a
   * horizontal scroll (0 at the leading edge) when the platform reports [position] with [origin] in
   * RTL: 0 already logical (Compose `ScrollState` / `LazyListState`), 1 negative, 2 from the
   * physical left edge.
   */
  fun logicalScrollPosition(
    position: Float,
    viewport: Float,
    content: Float,
    rtl: Boolean,
    origin: Int,
  ): Float =
    when {
      !rtl || origin == 0 -> position
      origin == 1 -> -position
      else -> (content - viewport).coerceAtLeast(0f) - position
    }

  /**
   * `core/src/scroll_primitives.rs::lazy_list_offset` (§13): a lazy list's `(offset, extent)` from
   * the sizes its items had when last laid out ([measured], index to size, for [itemCount] items);
   * items never measured count at the mean measured size. The ends are exact. `null` before any
   * item is measured. Linear in the number of measured items, not the item count.
   */
  fun lazyListOffset(
    measured: Map<Int, Float>,
    itemCount: Int,
    firstIndex: Int,
    firstScrollOffset: Float,
    spacing: Float,
    paddingBefore: Float,
    paddingAfter: Float,
    viewport: Float,
    canScrollBack: Boolean,
    canScrollForward: Boolean,
  ): Pair<Float, Float>? {
    var known = 0
    var knownSum = 0f
    var knownBefore = 0
    var knownSumBefore = 0f
    val first = firstIndex.coerceIn(0, itemCount.coerceAtLeast(0))
    for ((index, size) in measured) {
      if (index < 0 || index >= itemCount) continue
      known++
      knownSum += size
      if (index < first) {
        knownBefore++
        knownSumBefore += size
      }
    }
    if (known == 0) return null
    val mean = knownSum / known
    val content =
      knownSum +
        (itemCount - known) * mean +
        spacing * (itemCount - 1).coerceAtLeast(0) +
        paddingBefore +
        paddingAfter
    val extent = (content - viewport).coerceAtLeast(0f)
    val offset =
      when {
        !canScrollBack -> 0f
        !canScrollForward -> extent
        else -> knownSumBefore + (first - knownBefore) * mean + spacing * first + firstScrollOffset
      }
    return offset to extent
  }

  /**
   * `core/src/scroll_primitives.rs::scroll_transition_phase` (§13): 0 while a node spanning
   * `[itemStart, itemEnd]` is fully visible in (or covers) the viewport, running to -1 past the
   * leading edge and +1 past the trailing edge by the hidden fraction of min(node, viewport)
   * length. Logical coordinates along the scroll axis; rounded to 4 decimals.
   */
  fun scrollTransitionPhase(
    itemStart: Float,
    itemEnd: Float,
    viewportStart: Float,
    viewportEnd: Float,
  ): Float {
    val finite =
      itemStart.isFinite() && itemEnd.isFinite() && viewportStart.isFinite() && viewportEnd.isFinite()
    val viewportLen = viewportEnd - viewportStart
    if (!finite || viewportLen <= 0f) return 0f
    val len = itemEnd - itemStart
    val side = if (itemStart < viewportStart) -1f else 1f
    if (len <= 0f) return if (itemStart >= viewportStart && itemStart <= viewportEnd) 0f else side
    val visible = (minOf(itemEnd, viewportEnd) - maxOf(itemStart, viewportStart)).coerceAtLeast(0f)
    val ratio = (visible / minOf(len, viewportLen)).coerceAtMost(1f)
    if (ratio >= 1f) return 0f
    return kotlin.math.round(side * (1f - ratio) * 10_000f) / 10_000f
  }

  /**
   * `core/src/scroll_primitives.rs::scroll_transition_value` (§13): [identity] at phase 0,
   * interpolated to [leading] at -1 or [trailing] at +1 (null keeps the identity).
   */
  fun scrollTransitionValue(phase: Float, identity: Float, leading: Float?, trailing: Float?): Float {
    if (!phase.isFinite()) return identity
    val target = (if (phase < 0f) leading else trailing) ?: identity
    return identity + (target - identity) * minOf(kotlin.math.abs(phase), 1f)
  }

  /** `core/src/scroll_primitives.rs::next_auto_advance`; -1 stops. */
  fun nextAutoAdvance(current: Int, count: Int, loop: Boolean): Int =
    when {
      count <= 0 -> -1
      current + 1 < count -> current + 1
      loop && count > 1 -> 0
      else -> -1
    }

  fun snapPosition(snapMode: Int): SnapPosition =
    when (snapMode) {
      SNAP_CENTER -> SnapPosition.Center
      SNAP_END -> SnapPosition.End
      else -> SnapPosition.Start
    }
}

/** The scroll view triggers, in the order the builder checks them. */
internal val SCROLL_VIEW_TRIGGERS =
  listOf(
    ScrollPrimitives.TRIGGER_SCROLL,
    ScrollPrimitives.TRIGGER_SCROLL_START,
    ScrollPrimitives.TRIGGER_SCROLL_END,
  )

/**
 * The logical items of a scroll view (§13): its children, with a single wrapper STACK unwrapped and
 * repeater instances spliced in. Each entry is the item and its parent's handle.
 */
internal fun scrollLogicalItems(vp: Long, scroll: UpbNode): List<Pair<UpbNode, Long>> {
  var container = scroll
  if (scroll.childCount(vp) == 1) {
    val only = scroll.child(vp, 0)
    // A plain STACK only: APP_BAR / DIALOG_ACTIONS render through their builders, never as items.
    if (only.nodeTypeVal(vp) == ClientNodeType.STACK) container = only
  }
  val out = ArrayList<Pair<UpbNode, Long>>()
  container.forEachChild(vp) { c ->
    if (c.nodeTypeVal(vp) == ClientNodeType.EACH) {
      c.forEachChild(vp) { out.add(it to c.handle) }
    } else {
      out.add(c to container.handle)
    }
  }
  return out
}

/**
 * Index scrolling of one mounted scroll view: [count] logical items, [scrollTo] puts item `i` where
 * the alignment asks. Registered by the scroll view builder; the auto-advance job dies with it.
 */
internal class ScrollItemController(
  val snapMode: Int,
  val count: () -> Int,
  val scrollTo: suspend (index: Int, align: String, animated: Boolean) -> Unit,
) {
  @Volatile var autoAdvance: Job? = null
  @Volatile var cancelOnDrag: Boolean = true

  /** A user drag (§13): cancels the auto-advance unless it opted out. */
  fun onUserDrag() {
    if (cancelOnDrag) autoAdvance?.cancel()
  }
}

/** Mounted scroll views that index scroll can target, by viewport and node id. */
internal object ScrollItemControllers {
  private val controllers = ConcurrentHashMap<String, ScrollItemController>()

  /** Auto-advance jobs of targets without a controller (the fallback path). */
  private val fallbackJobs = ConcurrentHashMap<String, Job>()

  fun key(viewportState: AetherHostState?, nodeId: String): String =
    "${System.identityHashCode(viewportState)}:$nodeId"

  fun register(viewportState: AetherHostState?, nodeId: String, c: ScrollItemController) {
    controllers[key(viewportState, nodeId)] = c
  }

  fun unregister(viewportState: AetherHostState?, nodeId: String, c: ScrollItemController) {
    if (controllers.remove(key(viewportState, nodeId), c)) c.autoAdvance?.cancel()
  }

  fun get(viewportState: AetherHostState?, nodeId: String): ScrollItemController? =
    controllers[key(viewportState, nodeId)]

  /**
   * Scrolls [target] to logical item [index] (clamped) and, with [intervalMs] > 0, advances one
   * item per interval (§13). A later call on the same target replaces the auto-advance. [fallback]
   * serves a target with no registered controller (it scrolls by item node id).
   */
  fun scrollToItem(
    scope: CoroutineScope,
    viewportState: AetherHostState?,
    target: String,
    index: Long,
    align: String,
    animated: Boolean,
    intervalMs: Int,
    loop: Boolean,
    cancelOnInteraction: Boolean,
    fallback: ScrollItemController?,
  ) {
    val k = key(viewportState, target)
    val c = controllers[k] ?: fallback ?: return
    c.autoAdvance?.cancel()
    fallbackJobs.remove(k)?.cancel()
    val resolvedAlign = ScrollPrimitives.resolveAlign(align, c.snapMode)
    val first = ScrollPrimitives.clampIndex(index, c.count())
    if (first < 0) return
    c.cancelOnDrag = cancelOnInteraction
    val job = scope.launch {
      try {
        c.scrollTo(first, resolvedAlign, animated)
        if (intervalMs <= 0) return@launch
        var current = first
        while (true) {
          delay(intervalMs.toLong())
          val next = ScrollPrimitives.nextAutoAdvance(current, c.count(), loop)
          if (next < 0) break
          c.scrollTo(next, resolvedAlign, animated)
          current = next
        }
      } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
      } catch (e: Exception) {
        Log.v { "scrollToItem failed: ${e.message}" }
      }
    }
    if (intervalMs > 0) {
      c.autoAdvance = job
      if (controllers[k] !== c) fallbackJobs[k] = job
    }
  }
}

/** Index scrolling for a [LazyListState] whose lazy items are the logical items. */
internal fun lazyListItemController(state: LazyListState, snapMode: Int): ScrollItemController =
  ScrollItemController(
    snapMode = snapMode,
    count = { state.layoutInfo.totalItemsCount },
    scrollTo = { index, align, animated ->
      val info = state.layoutInfo
      var item = info.visibleItemsInfo.firstOrNull { it.index == index }
      if (item == null) {
        // Bring it on screen first; its size is only known once it is laid out.
        state.scrollToItem(index)
        item = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
      }
      if (item != null) {
        val viewport =
          (state.layoutInfo.viewportEndOffset - state.layoutInfo.viewportStartOffset).toFloat()
        val start = (item.offset - state.layoutInfo.viewportStartOffset).toFloat()
        val delta = ScrollPrimitives.alignDelta(start, start + item.size, viewport, align)
        if (delta != 0f) {
          if (animated) state.animateScrollBy(delta) else state.scrollBy(delta)
        }
      }
    },
  )

/**
 * The snap layout of a lazy list (§13). With `SCROLL_SNAP_DECELERATION_UNSPECIFIED` a fling moves
 * at most one item (no approach phase); with NORMAL it decays freely, then snaps.
 */
@OptIn(ExperimentalFoundationApi::class)
internal fun scrollSnapLayoutInfoProvider(
  state: LazyListState,
  snapMode: Int,
  deceleration: Int,
): SnapLayoutInfoProvider {
  val base = SnapLayoutInfoProvider(state, ScrollPrimitives.snapPosition(snapMode))
  if (deceleration == ScrollPrimitives.SNAP_DECELERATION_NORMAL) return base
  return object : SnapLayoutInfoProvider {
    override fun calculateApproachOffset(velocity: Float, decayOffset: Float): Float = 0f

    override fun calculateSnapOffset(velocity: Float): Float = base.calculateSnapOffset(velocity)
  }
}

/** Live geometry of a scroll view for its observers. */
internal class ScrollViewGeometry(
  /** Scroll offset along the axis (px). */
  val offset: () -> Float,
  /** Logical item spans relative to the viewport's leading edge, in pairs; null if unknown. */
  val spans: () -> FloatArray?,
  val viewport: () -> Float,
  val itemCount: () -> Int,
  val horizontal: Boolean,
)

/** [ScrollViewGeometry] of a lazy list whose lazy items are the logical items. */
internal fun lazyListGeometry(state: LazyListState, horizontal: Boolean): ScrollViewGeometry =
  ScrollViewGeometry(
    offset = {
      // Lazy lists have no absolute offset; this one is exact for fixed-size items and stable
      // otherwise (the first visible item's start plus how far it is scrolled).
      val first = state.layoutInfo.visibleItemsInfo.firstOrNull()
      if (first == null) 0f
      else
        (first.index * (first.size + state.layoutInfo.mainAxisItemSpacing) - first.offset).toFloat()
    },
    spans = {
      val info = state.layoutInfo
      val visible = info.visibleItemsInfo
      if (visible.isEmpty()) {
        FloatArray(0)
      } else {
        // Items before the first visible one are wholly before the viewport.
        val out = FloatArray((visible.last().index + 1) * 2) { -1f }
        for (it in visible) {
          val s = (it.offset - info.viewportStartOffset).toFloat()
          out[2 * it.index] = s
          out[2 * it.index + 1] = s + it.size
        }
        for (i in 0 until visible.first().index) {
          out[2 * i] = -2f
          out[2 * i + 1] = -1f
        }
        out
      }
    },
    viewport = {
      (state.layoutInfo.viewportEndOffset - state.layoutInfo.viewportStartOffset).toFloat()
    },
    itemCount = { state.layoutInfo.totalItemsCount },
    horizontal = horizontal,
  )

/**
 * Runs a scroll view's active item (`scroll_active_item_state_key`) and its `onScroll` /
 * `onScrollStart` / `onScrollEnd` triggers (§13). [dispatch] runs a trigger with its `$event`;
 * [writeActive] stores the active item. [controller] (if any) hears user drags.
 */
@Composable
internal fun ObserveScrollView(
  state: ScrollableState,
  interactionSource: InteractionSource,
  geometry: ScrollViewGeometry,
  snapMode: Int,
  activeKey: String?,
  triggers: Set<String>,
  controller: ScrollItemController?,
  writeActive: (Int) -> Unit,
  dispatch: (String, InteractionEvent) -> Unit,
) {
  val currentDispatch = rememberUpdatedState(dispatch)
  val currentWrite = rememberUpdatedState(writeActive)
  fun active(): Int {
    val spans = geometry.spans() ?: return -1
    return ScrollPrimitives.activeItem(spans, 0f, geometry.viewport(), snapMode)
  }
  fun event(type: String): InteractionEvent {
    val off = geometry.offset()
    return InteractionEvent(
      mapOf(
        "type" to type,
        "scrollX" to (if (geometry.horizontal) off else 0f),
        "scrollY" to (if (geometry.horizontal) 0f else off),
        "itemIndex" to active(),
        "itemCount" to geometry.itemCount(),
      )
    )
  }
  if (activeKey != null) {
    LaunchedEffect(state, activeKey) {
      snapshotFlow { active() }.distinctUntilChanged().collect { currentWrite.value(it) }
    }
  }
  val wantsStart = ScrollPrimitives.TRIGGER_SCROLL_START in triggers
  if (wantsStart || controller != null) {
    LaunchedEffect(interactionSource, controller) {
      interactionSource.interactions.collect {
        if (it is DragInteraction.Start) {
          controller?.onUserDrag()
          if (wantsStart) {
            currentDispatch.value(
              ScrollPrimitives.TRIGGER_SCROLL_START,
              event(ScrollPrimitives.TRIGGER_SCROLL_START),
            )
          }
        }
      }
    }
  }
  if (ScrollPrimitives.TRIGGER_SCROLL in triggers) {
    LaunchedEffect(state) {
      // Snapshot flows emit at most once per applied snapshot, i.e. per frame while scrolling.
      snapshotFlow { geometry.offset() }
        .distinctUntilChanged()
        .drop(1)
        .collect {
          currentDispatch.value(
            ScrollPrimitives.TRIGGER_SCROLL,
            event(ScrollPrimitives.TRIGGER_SCROLL),
          )
        }
    }
  }
  if (ScrollPrimitives.TRIGGER_SCROLL_END in triggers) {
    LaunchedEffect(state) {
      // `isScrollInProgress` covers the fling and the snap after it.
      snapshotFlow { state.isScrollInProgress }
        .distinctUntilChanged()
        .drop(1)
        .collect { inProgress ->
          if (!inProgress) {
            currentDispatch.value(
              ScrollPrimitives.TRIGGER_SCROLL_END,
              event(ScrollPrimitives.TRIGGER_SCROLL_END),
            )
          }
        }
    }
  }
}

/** Registers [controller] for [nodeId] while composed. */
@Composable
internal fun RegisterScrollItemController(
  viewportState: AetherHostState?,
  nodeId: String,
  controller: ScrollItemController,
) {
  if (nodeId.isEmpty()) return
  DisposableEffect(viewportState, nodeId, controller) {
    ScrollItemControllers.register(viewportState, nodeId, controller)
    onDispose { ScrollItemControllers.unregister(viewportState, nodeId, controller) }
  }
}

/**
 * Edge fade (§13): masks the content with a gradient along the scroll axis, transparent to opaque
 * over [startPx] at the leading edge and [endPx] at the trailing edge (flipped in RTL).
 */
internal fun Modifier.scrollEdgeFade(
  startPx: Float,
  endPx: Float,
  horizontal: Boolean,
  layoutDirection: LayoutDirection,
): Modifier {
  if (startPx <= 0f && endPx <= 0f) return this
  val rtl = horizontal && layoutDirection == LayoutDirection.Rtl
  return this.graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen).drawWithContent {
    drawContent()
    val len = if (horizontal) size.width else size.height
    if (len <= 0f) return@drawWithContent
    val lead = (startPx / len).coerceIn(0f, 1f)
    val trail = (endPx / len).coerceIn(0f, 1f)
    // Stops run from the physical start (left / top); RTL swaps the edges.
    val first = if (rtl) trail else lead
    val last = if (rtl) lead else trail
    val stops =
      arrayOf(
        0f to (if (first > 0f) Color.Transparent else Color.Black),
        first to Color.Black,
        (1f - last).coerceAtLeast(first) to Color.Black,
        1f to (if (last > 0f) Color.Transparent else Color.Black),
      )
    val brush =
      if (horizontal) {
        Brush.horizontalGradient(*stops, startX = 0f, endX = size.width)
      } else {
        Brush.verticalGradient(*stops, startY = 0f, endY = size.height)
      }
    drawRect(brush = brush, topLeft = Offset.Zero, size = size, blendMode = BlendMode.DstIn)
  }
}
