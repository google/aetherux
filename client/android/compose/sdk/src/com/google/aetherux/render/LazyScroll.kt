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

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.resolveColumnHorizontalAlignment
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// Lazy-by-default vertical ScrollView (PerfFlags.lazyScrollByDefault).
//
// Authored pages are almost always `ScrollView > Stack(padding, gap) > sections`. Rendered as-is
// that is one lazy item, so nothing virtualizes. [planLazyScrollItems] instead hoists the wrapper
// STACK's children (and splices a direct EACH's instances) into lazy items, and reproduces the
// eager layout exactly:
//  - the wrapper's (and the ScrollView's own) padding becomes `LazyColumn.contentPadding`;
//  - the gap *before* each item is added by [LazyScrollItemGap] around the item, so spacing is
//    per container (the wrapper's gap between its children, a spliced EACH's instances
//    included, since a repeater has no box of its own) exactly like the eager stack, and an item
//    that emits nothing takes no gap, like in a Column;
//  - each item gets the stack Column loop's stretch / align-self / fill-width treatment.
// Anything it cannot reproduce exactly makes it return null and the ScrollView stays eager.
//
// Known residual difference: the gap before item i is decided at plan time from whether an earlier
// item was planned, not from whether it emitted anything. If the *first* planned item emits nothing
// (a builder that renders nothing, or a child that gains `hidden` without having had a visibility
// flag when planned), the second item still gets the gap, where the eager `spacedBy` Column gives
// none. Overlays (DIALOG / DRAWER), the common empty-first-child case, never reach the planner:
// RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE keeps their ScrollView eager.

/**
 * True for content measured with an unbounded max height by a vertical scroll container (the eager
 * `Column.verticalScroll`, a lazy list's items). A vertical scroll container measured with an
 * infinite max height throws, eager or lazy alike, so a nested ScrollView under this only renders
 * at all when something else bounds it: a Column `weight` (the stack loop gives an unsized nested
 * ScrollView one), or its own `height` / `max-height`. The guard is conservative: it keeps a nested
 * ScrollView on the eager path it always had unless its own style bounds its height
 * ([hasBoundedHeight]), so the lazy default never changes how a weight-bounded nested scroll is
 * measured. Only provided while [PerfFlags.lazyScrollByDefault] is on; Dialog / Popup content
 * resets it to false (a new window with bounded constraints).
 */
internal val LocalInUnboundedVerticalScroll = staticCompositionLocalOf { false }

/** Maximum nesting depth of plain vertical child STACKs flattened by [planLazyScrollItems]. */
internal const val MAX_NESTED_STACK_DEPTH = 8

/**
 * The flattened item list of a lazily rendered vertical ScrollView.
 *
 * Item `i` renders node [itemHandles]`[i]` with parent [containerHandles]`[i]` (the wrapper STACK,
 * a spliced EACH, or the ScrollView itself) after a top gap of [topGapsDp]`[i]`. A placeholder item
 * stands for a spliced EACH with no visible instances: the eager Column still lays that EACH out as
 * an empty child, which takes the surrounding gap.
 *
 * Keys ([keyAt]) are authored ids where an item has a unique one, else node handles. Handles are
 * stable across in-place data updates and across a repeater append or keyed update, which keep the
 * surviving instances; a full repeater rebuild mints new handles but the same instance ids
 * (`<each>:k<key>:…` or `<each>:<index>:…`), so keying by id keeps those items' lazy state too.
 */
internal class LazyScrollPlan(
  val scrollViewHandle: Long,
  /** The hoisted wrapper STACK, or 0 when the items are the ScrollView's own children. */
  val wrapperHandle: Long,
  val itemHandles: LongArray,
  val containerHandles: LongArray,
  val topGapsDp: FloatArray,
  val placeholders: BooleanArray,
  val size: Int,
  val contentPadding: PaddingValues,
  val observedHandles: LongArray = LongArray(0),
  /**
   * The widest an item may be, in dp, when the hoisted wrapper is a centered column (`max-width`
   * with `align-self: center`); 0 when items take the list's full width. Items are capped at it and
   * centered between [contentPadding], where the eager column puts them.
   */
  val itemMaxWidthDp: Float = 0f,
) {
  /**
   * The list's left and right padding in px for a list [widthPx] wide: [contentPadding] plus, under
   * [itemMaxWidthDp], an equal share on each side of whatever width the capped items leave.
   */
  fun horizontalPaddingPx(
    widthPx: Int,
    density: Density,
    layoutDir: androidx.compose.ui.unit.LayoutDirection,
  ): IntArray {
    val left = with(density) { contentPadding.calculateLeftPadding(layoutDir).roundToPx() }
    val right = with(density) { contentPadding.calculateRightPadding(layoutDir).roundToPx() }
    if (itemMaxWidthDp <= 0f || widthPx <= 0) return intArrayOf(left, right)
    val cap = with(density) { itemMaxWidthDp.dp.roundToPx() }
    val extra = (widthPx - left - right - cap).coerceAtLeast(0) / 2
    return intArrayOf(left + extra, right + extra)
  }

  /** A lazy item's width cap: the item centered at [itemMaxWidthDp] at most (no-op without one). */
  fun itemWidthModifier(): Modifier =
    if (itemMaxWidthDp > 0f) {
      Modifier.fillMaxWidth()
        .wrapContentWidth(Alignment.CenterHorizontally)
        .widthIn(max = itemMaxWidthDp.dp)
    } else {
      Modifier
    }

  private var indexByHandle: HashMap<Long, Int>? = null
  private var keys: Array<Any>? = null
  private var contentTypes: LongArray? = null
  private var weights: IntArray? = null
  private var nonEmpty: BooleanArray? = null

  /**
   * The `LazyColumn` content type of item [index]: the item subtree's structural fingerprint, so a
   * recycled slot only ever receives an item that renders through the same branches (the node type
   * alone put nearly every card in one bucket, and a mismatched slot discards its nodes below the
   * root). Placeholders get [placeholderType]. Computed for the whole plan in one native call; if
   * the plan has more than [MAX_CONTENT_TYPES] distinct structures the rarest share one bucket.
   */
  fun contentTypeAt(vp: Long, index: Int, placeholderType: Any): Any {
    if (placeholders[index]) return placeholderType
    ensureTopologies(vp)
    return contentTypes!![index]
  }

  /** Node count of item [index]'s subtree (capped natively), for prefetch sizing. */
  fun weightAt(vp: Long, index: Int): Int {
    ensureTopologies(vp)
    return weights!![index]
  }

  /**
   * Whether item [index] always lays out to a non-empty box (natively decided, see
   * `UpbNodeTree::item_guaranteed_nonempty`), so its top gap can be plain padding instead of
   * [LazyScrollItemGap]'s measuring wrapper.
   */
  fun guaranteedNonEmptyAt(vp: Long, index: Int): Boolean {
    if (placeholders[index]) return false
    ensureTopologies(vp)
    return nonEmpty!![index]
  }

  private fun ensureTopologies(vp: Long) {
    if (contentTypes != null) return
    val handles = if (itemHandles.size == size) itemHandles else itemHandles.copyOf(size)
    val topologies = ItemTopologies.of(vp, handles)
    nonEmpty = topologies.nonEmpty
    weights = topologies.weights
    contentTypes = topologies.contentTypes
  }

  /** Mean subtree node count over the non-placeholder items (0 for an empty plan). */
  fun meanWeight(vp: Long): Float {
    ensureTopologies(vp)
    val w = weights!!
    var sum = 0L
    var n = 0
    for (i in 0 until size) {
      if (placeholders[i]) continue
      sum += w[i]
      n++
    }
    return if (n == 0) 0f else sum.toFloat() / n
  }

  /**
   * Whether hosting this plan in [FlatRecyclerList] avoids creating multiple child `ComposeView`
   * (`AndroidComposeView`) hosts for a short, static, non-virtualized `<ScrollView>`.
   *
   * Author-virtualized lists, repeater-backed feeds, and long lists (>=
   * [FLAT_ALWAYS_ELIGIBLE_ITEMS] items) always use the flat host. Short static pages with 2+
   * statically classified [FLAT_MODE_COMPOSE] items stay on `LazyColumn` so cold mount does not
   * instantiate a separate `AndroidComposeView` composition root per `FLAT_MODE_COMPOSE` section.
   *
   * A plan with an item that glides on its moves within the list (`BOUNDS_ORIGIN_ROOT` X/Y change
   * tracks, §17.7) is never eligible: the flat host has no item animator and composes each row in
   * its own owner, so only the `LazyColumn`'s `animateItem` ([boundsItemModifier]) can glide it.
   */
  fun isFlatCanvasEligible(
    vp: Long,
    isVirtualized: Boolean,
    hasPendingRepeaters: Boolean,
  ): Boolean {
    if (hasRootBoundsMoveItem(vp)) return false
    if (isVirtualized || hasPendingRepeaters || size >= FLAT_ALWAYS_ELIGIBLE_ITEMS) return true
    var composeItems = 0
    for (i in 0 until size) {
      if (placeholders[i]) continue
      val mode =
        try {
          UpbTreeBridge.nativeGetSubtreeFlatMode(vp, itemHandles[i])
        } catch (_: UnsatisfiedLinkError) {
          FLAT_MODE_PURE
        }
      if (mode == FLAT_MODE_COMPOSE) {
        composeItems++
        if (composeItems >= 2) return false
      }
    }
    return true
  }

  /**
   * Whether an item has `BOUNDS_ORIGIN_ROOT` `BOUNDS_X` / `BOUNDS_Y` change tracks, the items
   * [boundsItemModifier] animates (§17.7). The cheap animation render flag gates the track scan.
   */
  private fun hasRootBoundsMoveItem(vp: Long): Boolean {
    for (i in 0 until size) {
      if (placeholders[i]) continue
      val node = UpbNode(itemHandles[i])
      val animated =
        try {
          (node.renderFlags(vp) and RENDER_FLAG_HAS_ANIMATION) != 0L
        } catch (_: UnsatisfiedLinkError) {
          false
        }
      if (animated && rootBoundsChangeTiming(node, vp) != null) return true
    }
    return false
  }

  /**
   * The `LazyColumn` key of item [index]: `"id:<authored id>"` for the first item carrying a
   * non-empty id, else its handle (a `Long`, so the two never collide). Computed for the whole plan
   * at once, since uniqueness is a property of the whole list.
   */
  fun keyAt(vp: Long, index: Int): Any {
    val k =
      keys
        ?: run {
            val seen = HashSet<String>(size * 2)
            Array<Any>(size) { i ->
              val h = itemHandles[i]
              val id = if (placeholders[i]) "" else UpbNode(h).id(vp)
              if (id.isNotEmpty() && seen.add(id)) "id:$id" else h
            }
          }
          .also { keys = it }
    return k[index]
  }

  /**
   * The index of the item whose [keyAt] is [key], or -1. Searches outward from [hint], so an item
   * that moved by a few places is found without scanning the whole plan.
   */
  fun indexOfKey(vp: Long, key: Any, hint: Int): Int {
    if (size == 0) return -1
    val start = hint.coerceIn(0, size - 1)
    for (d in 0 until size) {
      val after = start + d
      val before = start - d
      if (after >= size && before < 0) break
      if (after < size && keyAt(vp, after) == key) return after
      if (d > 0 && before >= 0 && keyAt(vp, before) == key) return before
    }
    return -1
  }

  /**
   * The item index rendering [handle], or -1. A spliced EACH or flattened STACK (not itself an
   * item) maps to its first instance/child, or to its placeholder when it has none.
   */
  fun indexOfHandle(handle: Long, vp: Long = 0L): Int {
    val map =
      indexByHandle
        ?: HashMap<Long, Int>(size * 2).also { m ->
          for (i in 0 until size) {
            var container = containerHandles[i]
            var depth = 0
            while (
              container != 0L &&
                container != INVALID_NODE_HANDLE &&
                container != scrollViewHandle &&
                container != wrapperHandle &&
                depth < MAX_NESTED_STACK_DEPTH + 2
            ) {
              m.putIfAbsent(container, i)
              if (vp == 0L) break
              container = UpbNode(container).parent(vp).handle
              depth++
            }
          }
          for (i in 0 until size) m[itemHandles[i]] = i
          indexByHandle = m
        }
    return map[handle] ?: -1
  }

  /**
   * The item index containing the node with authored id [targetId], or null if it is not inside
   * this list. The wrapper and the ScrollView themselves map to item 0.
   */
  fun indexOfId(vp: Long, targetId: String): Int? {
    if (targetId.isEmpty() || size == 0) return null
    var node = upbFindById(vp, targetId)
    var depth = 0
    while (node.isValid && depth < MAX_ANCESTOR_WALK) {
      val h = node.handle
      if (h == wrapperHandle || h == scrollViewHandle) return 0
      val idx = indexOfHandle(h, vp)
      if (idx >= 0) return idx
      node = node.parent(vp)
      depth++
    }
    return null
  }

  /**
   * [indexOfId], but only the item that is, or holds, the node with id [targetId]: null where
   * [indexOfId] falls back to a container's first item (the node's repeater, the wrapper, the
   * ScrollView), as for rows mounted since this plan was made.
   */
  fun itemIndexOfId(vp: Long, targetId: String): Int? {
    if (targetId.isEmpty() || size == 0) return null
    var node = upbFindById(vp, targetId)
    var depth = 0
    while (node.isValid && depth < MAX_ANCESTOR_WALK) {
      val h = node.handle
      if (h == wrapperHandle || h == scrollViewHandle) return null
      val idx = indexOfHandle(h, vp)
      if (idx >= 0 && itemHandles[idx] == h) return idx
      node = node.parent(vp)
      depth++
    }
    return null
  }

  internal companion object {
    const val MAX_ANCESTOR_WALK = 512

    /** Lists at or above this item count always use the flat canvas host. */
    const val FLAT_ALWAYS_ELIGIBLE_ITEMS = 32

    /** More distinct content types than this fragments the reuse pool more than it helps. */
    const val MAX_CONTENT_TYPES = 16

    /** The bucket the rarest structures share once a plan exceeds [MAX_CONTENT_TYPES]. */
    const val SHARED_CONTENT_TYPE = Long.MIN_VALUE

    /**
     * Keeps the [MAX_CONTENT_TYPES] - 1 most frequent values of [types] (ties by first appearance)
     * and rewrites every other value to [SHARED_CONTENT_TYPE], in place.
     */
    fun foldRareContentTypes(types: LongArray) {
      val frequency = LinkedHashMap<Long, Int>()
      for (t in types) frequency[t] = (frequency[t] ?: 0) + 1
      if (frequency.size <= MAX_CONTENT_TYPES) return
      val kept =
        frequency.entries
          .sortedByDescending { it.value }
          .take(MAX_CONTENT_TYPES - 1)
          .mapTo(HashSet()) { it.key }
      for (i in types.indices) if (types[i] !in kept) types[i] = SHARED_CONTENT_TYPE
    }
  }
}

/** `TOPOLOGY_NONEMPTY_BIT` in `jni_node_tree.rs`: set in a native count for a non-empty item. */
internal const val TOPOLOGY_NONEMPTY_BIT = 1 shl 30

/**
 * The structural fingerprints, subtree node counts and non-empty guarantees of a run of lazy items,
 * from one native call ([UpbTreeBridge.nativeTreeItemTopologies]). If that call fails every item
 * falls back to its node type, one bucket per type, as before this existed.
 */
internal class ItemTopologies
private constructor(
  /** Folded to at most [LazyScrollPlan.MAX_CONTENT_TYPES] buckets; a `LazyColumn` contentType. */
  val contentTypes: LongArray,
  /** Subtree node counts, capped natively, for prefetch sizing. */
  val weights: IntArray,
  /** See `UpbNodeTree::item_guaranteed_nonempty`. */
  val nonEmpty: BooleanArray,
) {
  internal companion object {
    fun of(vp: Long, handles: LongArray): ItemTopologies {
      val n = handles.size
      val hashes = LongArray(n)
      val counts = IntArray(n)
      val filled = n > 0 && UpbTreeBridge.nativeTreeItemTopologies(vp, handles, hashes, counts) == n
      if (!filled) {
        // The previous behaviour: one bucket per node type.
        for (i in 0 until n) {
          hashes[i] = UpbNode(handles[i]).type(vp).toLong()
          counts[i] = 1
        }
      }
      LazyScrollPlan.foldRareContentTypes(hashes)
      val nonEmpty = BooleanArray(n)
      for (i in 0 until n) {
        nonEmpty[i] = filled && (counts[i] and TOPOLOGY_NONEMPTY_BIT) != 0
        counts[i] = counts[i] and TOPOLOGY_NONEMPTY_BIT.inv()
      }
      return ItemTopologies(hashes, counts, nonEmpty)
    }
  }
}

/**
 * The structural `contentType`s of [count] sibling lazy items, computed on first use in one native
 * call and reused for every later index, so the `contentType` lambda that `LazyListScope.items`
 * calls per index does no JNI. For lazy runs outside a [LazyScrollPlan] (a virtualized ScrollView's
 * children, a spliced EACH's instances), which otherwise bucket every card by its root node type
 * alone -- see [LazyScrollPlan.contentTypeAt] for why that recycles slots badly.
 */
internal class LazySiblingContentTypes(
  private val vp: Long,
  private val count: Int,
  private val handleAt: (Int) -> Long,
) {
  private var types: LongArray? = null

  fun at(index: Int): Any {
    val resolved =
      types
        ?: ItemTopologies.of(vp, LongArray(count) { handleAt(it) }).contentTypes.also { types = it }
    return if (index in resolved.indices) resolved[index] else LazyScrollPlan.SHARED_CONTENT_TYPE
  }
}

/** Items at or below this mean node count prefetch one viewport ahead. */
internal const val PREFETCH_LIGHT_ITEM_NODES = 8f

/** Items at or above this mean node count prefetch the maximum [PREFETCH_MAX_AHEAD] viewports. */
internal const val PREFETCH_HEAVY_ITEM_NODES = 40f

internal const val PREFETCH_MIN_AHEAD = 0.5f
internal const val PREFETCH_MAX_AHEAD = 0.75f

internal const val PREFETCH_MIN_BEHIND = 0.25f
internal const val PREFETCH_MAX_BEHIND = 0.35f

/**
 * How many viewports ahead a lazy ScrollView prefetches for items averaging [meanItemNodes] nodes:
 * linear from [PREFETCH_MIN_AHEAD] (light items) to [PREFETCH_MAX_AHEAD] (heavy items), so heavy
 * cards are composed and measured in idle time before they scroll into view. Capped because every
 * prefetched item is held in composition.
 */
internal fun weightedPrefetchAheadFraction(meanItemNodes: Float): Float {
  val t =
    ((meanItemNodes - PREFETCH_LIGHT_ITEM_NODES) /
        (PREFETCH_HEAVY_ITEM_NODES - PREFETCH_LIGHT_ITEM_NODES))
      .coerceIn(0f, 1f)
  return PREFETCH_MIN_AHEAD + t * (PREFETCH_MAX_AHEAD - PREFETCH_MIN_AHEAD)
}

/**
 * How many viewports behind a lazy ScrollView retains in composition for items averaging
 * [meanItemNodes] nodes: linear from [PREFETCH_MIN_BEHIND] to [PREFETCH_MAX_BEHIND] so direction
 * reversals and short scroll-backs reuse already-composed items without re-measuring.
 */
internal fun weightedPrefetchBehindFraction(meanItemNodes: Float): Float {
  val t =
    ((meanItemNodes - PREFETCH_LIGHT_ITEM_NODES) /
        (PREFETCH_HEAVY_ITEM_NODES - PREFETCH_LIGHT_ITEM_NODES))
      .coerceIn(0f, 1f)
  return PREFETCH_MIN_BEHIND + t * (PREFETCH_MAX_BEHIND - PREFETCH_MIN_BEHIND)
}

/**
 * A prefetch window of [aheadFraction] viewports ahead and [behindFraction] viewports behind.
 * Pausable composition makes the ahead work interruptible, and keeping a modest behind window
 * avoids tearing down and recomposing items on direction reversals. Mutable so a plan change can
 * resize it without resetting the list state.
 */
internal class WeightedCacheWindow(
  @Volatile var aheadFraction: Float,
  @Volatile var behindFraction: Float = PREFETCH_MIN_BEHIND,
  @Volatile var minOverscanPx: Int = 0,
) {
  fun Density.calculateAheadWindow(viewport: Int): Int =
    maxOf((aheadFraction * viewport).roundToInt(), minOverscanPx)

  fun Density.calculateBehindWindow(viewport: Int): Int =
    maxOf((behindFraction * viewport).roundToInt(), minOverscanPx)
}

/**
 * The extent, in pixels, of the window `scroll_overscan_count` keeps realised on each side of a
 * lazy list's viewport: [rows] rows of [fixedRowPx] (the scroll view's `scroll_item_height`) or,
 * without a fixed row height, of [averageItemPx] (the visible items' average extent). 0 for no
 * overscan. Mirrors iOS `overscanLookahead` (LazyScroll.swift), which counts the same rows.
 */
internal fun overscanWindowPx(rows: Int, fixedRowPx: Int?, averageItemPx: Int): Int {
  if (rows <= 0) return 0
  val rowPx = fixedRowPx?.takeIf { it > 0 } ?: averageItemPx
  return rows * rowPx.coerceAtLeast(0)
}

/**
 * Re-anchors [state] on its first visible item when [plan] (the list about to be measured) moved
 * that item, i.e. items were inserted or removed before it. Call from a `SideEffect`, which runs
 * after the new plan is composed and before the list measures it.
 *
 * `LazyColumn` keeps the first visible item by key on its own, but the cache window's keep-around
 * range (`CacheWindowLogic.keepAroundItems`) is stored as item indices and is not remapped on a
 * dataset change: after N items are inserted above the viewport, the next measure composes every
 * index from the stale window start to the new first visible index, i.e. all N inserted items,
 * off-screen, in one frame. `requestScrollToItem` to a new position resets the window, so only the
 * visible (and later prefetched) items compose. Skipped while a scroll is in progress, since it
 * would cancel the scroll.
 *
 * Returns whether it re-anchored.
 */
internal fun reanchorIfFirstVisibleItemMoved(
  state: LazyListState,
  plan: LazyScrollPlan,
  vp: Long,
): Boolean {
  if (state.isScrollInProgress || plan.size == 0) return false
  val first = state.firstVisibleItemIndex
  val key = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == first }?.key ?: return false
  if (first < plan.size && plan.keyAt(vp, first) == key) return false
  val moved = plan.indexOfKey(vp, key, first)
  if (moved < 0 || moved == first) return false
  state.requestScrollToItem(moved, state.firstVisibleItemScrollOffset)
  return true
}

/**
 * A lazy ScrollView's scroll-to-id target, registered per viewport with [ScrollRegistry] while it
 * is composed. [plan] and [coordinates] are refreshed by the ScrollView on every composition /
 * placement. Exactly one of [state] (a `LazyColumn`) and [flat] (a flat canvas list,
 * [PerfFlags.flatCanvasLists]) is set.
 */
internal class LazyScrollTarget(
  val state: LazyListState?,
  val flat: FlatListState? = null,
  val eagerFlat: FlatScrollView? = null,
) {
  @Volatile var plan: LazyScrollPlan? = null
  @Volatile var vp: Long = 0L
  @Volatile var coordinates: LayoutCoordinates? = null

  /** See [LazyScrollPlan.indexOfId]. */
  fun indexOfId(targetId: String): Int? {
    val p = plan ?: return null
    val v = vp
    if (v == 0L) return null
    return p.indexOfId(v, targetId)
  }

  /** See [LazyScrollPlan.itemIndexOfId]. */
  fun itemIndexOfId(targetId: String): Int? {
    val p = plan ?: return null
    val v = vp
    if (v == 0L) return null
    return p.itemIndexOfId(v, targetId)
  }
}

/**
 * Whether [node]'s height is bounded by its own style (a fixed or max height), so it can host a
 * `LazyColumn` even inside an unbounded vertical scroll.
 */
internal fun hasBoundedHeight(node: UpbNode, vp: Long, viewportState: AetherHostState?): Boolean {
  if ((node.renderFlags(vp) and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) == 0L) return false
  return node.heightDp(vp, viewportState) != null || node.maxHeightDp(vp, viewportState) != null
}

/**
 * Whether [child] of [parent] renders full-width, as `shouldFillWidthForNode` decides for a node
 * with no align-self / flex / size other than `width: 100%` (all the predicates here allow): only
 * the parent's `align_items` matters (`null`, `""`, or `"stretch"`).
 */
private fun parentStretchesChild(
  parent: UpbNode,
  vp: Long,
  flags: Long = parent.renderFlags(vp),
): Boolean {
  if ((flags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) == 0L) return true
  if (
    PerfFlags.precomputedTreeAndAbi && (flags and RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) == 0L
  ) {
    return true
  }
  return when (parent.alignItemsStr(vp)?.trim()?.lowercase()) {
    null,
    "",
    "stretch" -> true
    else -> false
  }
}

private fun hasHostOverride(type: String, viewportState: AetherHostState?): Boolean {
  if (ComponentRegistry.hasCustomOverride(type)) return true
  val overrides = viewportState?._runtimeScope?._componentOverrides ?: return false
  if (overrides.isEmpty()) return false
  return overrides.keys.any { it.equals(type, ignoreCase = true) }
}

private fun columnChildHasExplicitWidth(
  child: UpbNode,
  childFlags: Long,
  vp: Long,
  viewportState: AetherHostState,
): Boolean {
  if (PerfFlags.precomputedTreeAndAbi && (childFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) == 0L) {
    return false
  }
  val childHasSize = (childFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L
  val childHasLayout = (childFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) != 0L
  return childHasSize &&
    ((childHasLayout &&
      (child.widthFraction(vp) != null || child.widthDp(vp, viewportState) != null)) ||
      child.imageWidth(vp) > 0)
}

/** Slots of the packed plan `UpbTreeBridge.nativePlanLazyScroll` returns. */
private const val PACKED_HEADER_LEN = 5
private const val PACKED_PADDING_LEN = 12
private const val PACKED_ITEM_STRIDE = 3
private const val PACKED_PLACEHOLDER_BIT = 1L shl 32
/** Trailing slots after the observed handles: the item width cap (`f32` dp bits, 0 for none). */
private const val PACKED_TRAILER_LEN = 1

/** The packed padding edge at [slot] (an `f32` dp, NaN when unset). */
private fun packedEdge(packed: LongArray, slot: Int): TypedEdge? {
  val dp = Float.fromBits(packed[PACKED_HEADER_LEN + slot].toInt())
  return if (dp.isNaN()) null else TypedEdge.ofDp(dp)
}

/** The six packed padding edges starting at [first] (`left, top, right, bottom, start, end`). */
private fun packedInsets(packed: LongArray, first: Int): TypedEdgeInsets? {
  val insets =
    TypedEdgeInsets(
      left = packedEdge(packed, first),
      top = packedEdge(packed, first + 1),
      right = packedEdge(packed, first + 2),
      bottom = packedEdge(packed, first + 3),
      start = packedEdge(packed, first + 4),
      end = packedEdge(packed, first + 5),
    )
  return if (insets.isEmpty) null else insets
}

/**
 * Plans the lazy items of vertical ScrollView [scrollView], or returns null when a lazy list could
 * not reproduce the eager layout exactly (the caller then renders the eager `Column`).
 *
 * The plan comes from the shared Rust planner (`core/lazy_scroll`, `plan_lazy_scroll_items`) in one
 * native call ([UpbTreeBridge.nativePlanLazyScroll]), so Android, iOS and Web decide alike: the
 * items are the children of the ScrollView's sole child when that child is a hoistable wrapper
 * STACK, else the ScrollView's own children; a spliceable EACH contributes its visible instances
 * and a plain vertical child STACK under a hoisted wrapper its children. Any item with
 * [RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE] or that the stack Column loop would give a
 * `weight` makes the whole plan null. `core/lazy_scroll/README.md` has the rules.
 *
 * Must be called during composition: it reads the version state of every node the planner's answer
 * depends on (the ScrollView, the wrapper, every EACH and flattened STACK, every child with a
 * visibility binding; the native call reports them), so the ScrollView recomposes (and re-plans)
 * when any of them changes.
 *
 * @param paddingViewportState unused since padding tokens resolve natively; kept for callers.
 */
@Suppress("UNUSED_PARAMETER")
internal fun planLazyScrollItems(
  vp: Long,
  scrollView: UpbNode,
  viewportState: AetherHostState,
  paddingViewportState: AetherHostState?,
  isVirtualized: Boolean = false,
  observeComposeVersions: Boolean = true,
): LazyScrollPlan? {
  if (observeComposeVersions) {
    viewportState.versionOf(scrollView.handle).intValue
  }
  val hostOverrides =
    (if (hasHostOverride("STACK", viewportState)) 1 else 0) or
      (if (hasHostOverride("EACH", viewportState)) 2 else 0)
  val packed =
    UpbTreeBridge.nativePlanLazyScroll(
      vp,
      scrollView.handle,
      isVirtualized,
      hostOverrides,
      effectiveViewportWidthDp(viewportState),
      effectiveViewportHeightDp(viewportState),
    ) ?: return null
  if (packed.size < PACKED_HEADER_LEN + PACKED_PADDING_LEN) return null
  val status = packed[0]
  val size = packed[3].toInt()
  val observedCount = packed[4].toInt()
  val itemsStart = PACKED_HEADER_LEN + PACKED_PADDING_LEN
  val observedStart = itemsStart + size * PACKED_ITEM_STRIDE
  if (packed.size < observedStart + observedCount) return null
  val observedHandles = LongArray(observedCount + 1)
  observedHandles[0] = scrollView.handle
  for (i in 0 until observedCount) {
    val h = packed[observedStart + i]
    observedHandles[i + 1] = h
    if (observeComposeVersions) {
      viewportState.versionOf(h).intValue
    }
  }
  if (status < 0) return null

  val itemHandles = LongArray(size)
  val containerHandles = LongArray(size)
  val topGapsDp = FloatArray(size)
  val placeholders = BooleanArray(size)
  for (i in 0 until size) {
    val o = itemsStart + i * PACKED_ITEM_STRIDE
    itemHandles[i] = packed[o]
    containerHandles[i] = packed[o + 1]
    topGapsDp[i] = Float.fromBits(packed[o + 2].toInt())
    placeholders[i] = (packed[o + 2] and PACKED_PLACEHOLDER_BIT) != 0L
  }
  val wrapperHandle = packed[2]
  val svPadding = packedInsets(packed, 0)
  val wrapperPadding = packedInsets(packed, 6)

  val hasLogical =
    svPadding?.start != null ||
      svPadding?.end != null ||
      wrapperPadding?.start != null ||
      wrapperPadding?.end != null
  val hasPhysical =
    svPadding?.left != null ||
      svPadding?.right != null ||
      wrapperPadding?.left != null ||
      wrapperPadding?.right != null
  val topPad = edgeDp(svPadding?.top) + edgeDp(wrapperPadding?.top)
  val bottomPad = edgeDp(svPadding?.bottom) + edgeDp(wrapperPadding?.bottom)
  val contentPadding =
    if (!hasLogical) {
      PaddingValues.Absolute(
        left = edgeDp(svPadding?.left) + edgeDp(wrapperPadding?.left),
        top = topPad,
        right = edgeDp(svPadding?.right) + edgeDp(wrapperPadding?.right),
        bottom = bottomPad,
      )
    } else if (!hasPhysical) {
      PaddingValues(
        start = edgeDp(svPadding?.start) + edgeDp(wrapperPadding?.start),
        top = topPad,
        end = edgeDp(svPadding?.end) + edgeDp(wrapperPadding?.end),
        bottom = bottomPad,
      )
    } else {
      object : PaddingValues {
        override fun calculateLeftPadding(
          layoutDirection: androidx.compose.ui.unit.LayoutDirection
        ) =
          edgeDp(svPadding?.effectiveLeft(layoutDirection)) +
            edgeDp(wrapperPadding?.effectiveLeft(layoutDirection))

        override fun calculateTopPadding() = topPad

        override fun calculateRightPadding(
          layoutDirection: androidx.compose.ui.unit.LayoutDirection
        ) =
          edgeDp(svPadding?.effectiveRight(layoutDirection)) +
            edgeDp(wrapperPadding?.effectiveRight(layoutDirection))

        override fun calculateBottomPadding() = bottomPad
      }
    }
  return LazyScrollPlan(
    scrollViewHandle = scrollView.handle,
    wrapperHandle = wrapperHandle,
    itemHandles = itemHandles,
    containerHandles = containerHandles,
    topGapsDp = topGapsDp,
    placeholders = placeholders,
    size = size,
    contentPadding = contentPadding,
    observedHandles = observedHandles,
    itemMaxWidthDp =
      if (packed.size >= observedStart + observedCount + PACKED_TRAILER_LEN) {
        Float.fromBits(packed[observedStart + observedCount].toInt()).takeIf { it > 0f } ?: 0f
      } else {
        0f
      },
  )
}

private fun edgeDp(edge: TypedEdge?) = edge?.dp ?: 0.dp

/**
 * Wraps a lazy item's [content] and adds [topGapDp] above it only when [content] produces at least
 * one non-zero placeable, so an item that emits nothing takes no gap (matching an eager `Column`).
 */
@Composable
internal fun LazyScrollItemGap(
  topGapDp: Float,
  modifier: Modifier = Modifier,
  content: @Composable () -> Unit,
) {
  if (topGapDp <= 0f) {
    content()
    return
  }
  Layout(content = content, modifier = modifier) { measurables, constraints ->
    if (measurables.isEmpty()) {
      return@Layout layout(0, 0) {}
    }
    val itemConstraints = constraints.copy(minHeight = 0)
    if (measurables.size == 1) {
      val placeable = measurables[0].measure(itemConstraints)
      if (placeable.width == 0 && placeable.height == 0) {
        return@Layout layout(0, 0) {}
      }
      val gapPx = topGapDp.dp.roundToPx()
      return@Layout layout(placeable.width, placeable.height + gapPx) {
        placeable.placeRelative(0, gapPx)
      }
    }
    val placeables = measurables.map { it.measure(itemConstraints) }
    var maxW = 0
    var totalH = 0
    for (p in placeables) {
      if (p.width > maxW) maxW = p.width
      totalH += p.height
    }
    if (maxW == 0 && totalH == 0) {
      return@Layout layout(0, 0) {}
    }
    val gapPx = topGapDp.dp.roundToPx()
    layout(maxW, totalH + gapPx) {
      var y = gapPx
      for (p in placeables) {
        p.placeRelative(0, y)
        y += p.height
      }
    }
  }
}

/**
 * The cross-axis modifier a lazy item gets in place of the eager layout's (top spacing is added by
 * [LazyScrollItemGap] around the item): for a wrapper / EACH container, the stack Column loop's
 * treatment -- fill the width when the container stretches and the child has no align-self or
 * explicit width, else position it by its align-self or the container's `align_items`
 * (`Modifier.align` in a Column; a full-width `wrapContentWidth` here, which places it
 * identically). Children of the ScrollView itself get nothing, as in the eager `Column`
 * (start-aligned, no stretch).
 */
internal fun lazyScrollItemModifier(
  plan: LazyScrollPlan,
  index: Int,
  vp: Long,
  viewportState: AetherHostState,
): Modifier {
  val containerHandle = plan.containerHandles[index]
  if (containerHandle == plan.scrollViewHandle) return Modifier
  val container = UpbNode(containerHandle)
  val containerFlags = container.renderFlags(vp)
  val child = UpbNode(plan.itemHandles[index])
  val childFlags = child.renderFlags(vp)
  val precomputed = PerfFlags.precomputedTreeAndAbi
  val alignItems =
    if (
      (containerFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L &&
        (!precomputed || (containerFlags and RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0L)
    ) {
      container.alignItemsStr(vp)
    } else {
      null
    }
  val isStretch = parentStretchesChild(container, vp, containerFlags)
  val alignSelf =
    if (
      (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L &&
        (!precomputed || (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L)
    ) {
      child.alignSelfStr(vp)
    } else {
      null
    }
  if (
    isStretch &&
      alignSelf == null &&
      !columnChildHasExplicitWidth(child, childFlags, vp, viewportState)
  ) {
    return Modifier.fillMaxWidth()
  }
  val align = resolveHorizontalAlignment(alignSelf) ?: resolveColumnHorizontalAlignment(alignItems)
  return if (align == Alignment.Start) Modifier else Modifier.fillMaxWidth().wrapContentWidth(align)
}

private val NO_PENDING_REPEATERS = LongArray(0)

/**
 * The repeaters (`EACH`) of [scrollView] whose window ([PerfFlags.repeaterWindow]) leaves items
 * unmounted: among its children and those of its sole `STACK` child, which is where the core
 * windows them. Reads each one's version state, so the caller recomposes as more mount.
 */
internal fun pendingRepeaters(
  scrollView: UpbNode,
  vp: Long,
  viewportState: AetherHostState,
  observeComposeVersions: Boolean = true,
): LongArray {
  // An outgoing screen's snapshot tree is not the live one the core windows.
  if (vp != viewportState.getRawHandleOrZero()) return NO_PENDING_REPEATERS
  var pending: LongArray? = null
  fun scan(container: UpbNode) {
    for (i in 0 until container.childCount(vp)) {
      val child = container.child(vp, i)
      if (child.nodeTypeVal(vp) != ClientNodeType.EACH) continue
      if (observeComposeVersions) {
        viewportState.versionOf(child.handle).intValue
      }
      if (viewportState.repeaterPending(child.handle) > 0) {
        pending = (pending ?: NO_PENDING_REPEATERS) + child.handle
      }
    }
  }
  scan(scrollView)
  if (scrollView.childCount(vp) == 1) {
    val only = scrollView.child(vp, 0)
    // A plain STACK only, as the core planner hoists (APP_BAR / DIALOG_ACTIONS are builders).
    if (only.nodeTypeVal(vp) == ClientNodeType.STACK) scan(only)
  }
  return pending ?: NO_PENDING_REPEATERS
}

/**
 * Mounts every remaining item of the [pending] repeaters, off the main thread: for a ScrollView
 * that renders them some other way than through a [LazyScrollPlan] (eagerly, horizontally, or as a
 * legacy virtualized list), which shows every item.
 */
@Composable
internal fun MaterializeAllRepeaters(pending: LongArray, viewportState: AetherHostState) {
  if (pending.isEmpty()) return
  LaunchedEffect(viewportState, pending.contentHashCode()) {
    withContext(Dispatchers.Default) {
      for (handle in pending) viewportState.materializeRepeaterFromBackground(handle, -1)
    }
  }
}

/**
 * Mounts more items of the [pending] repeaters as [listState] scrolls toward the last mounted one,
 * a window at a time ([PerfFlags.repeaterWindow]) and off the main thread, so a long list mounts
 * natively only a little ahead of what the lazy list composes. A repeater [plan] does not splice
 * into items renders as one item, so all of it is mounted.
 */
@Composable
internal fun LoadWindowedRepeaters(
  listState: LazyListState,
  plan: LazyScrollPlan,
  pending: LongArray,
  viewportState: AetherHostState,
  overscanRows: Int = 0,
) {
  LoadWindowedRepeaters(
    listKey = listState,
    position = {
      val info = listState.layoutInfo
      (info.visibleItemsInfo.lastOrNull()?.index ?: 0) to info.totalItemsCount
    },
    plan = plan,
    pending = pending,
    viewportState = viewportState,
    overscanRows = overscanRows,
  )
}

/** [LoadWindowedRepeaters] for a flat canvas list ([PerfFlags.flatCanvasLists]). */
@Composable
internal fun LoadWindowedRepeaters(
  listState: FlatListState,
  plan: LazyScrollPlan,
  pending: LongArray,
  viewportState: AetherHostState,
  overscanRows: Int = 0,
) {
  LoadWindowedRepeaters(
    listKey = listState,
    position = {
      listState.observeScrollState()
      listState.lastVisibleIndex.coerceAtLeast(0) to listState.totalItems
    },
    plan = plan,
    pending = pending,
    viewportState = viewportState,
    overscanRows = overscanRows,
  )
}

/**
 * Shared body of the [LoadWindowedRepeaters] overloads: [position] reads the list's last visible
 * index and item count from snapshot state; [listKey] restarts the loader for a new list.
 */
@Composable
private fun LoadWindowedRepeaters(
  listKey: Any,
  position: () -> Pair<Int, Int>,
  plan: LazyScrollPlan,
  pending: LongArray,
  viewportState: AetherHostState,
  overscanRows: Int = 0,
) {
  if (pending.isEmpty()) return
  val currentPlan by rememberUpdatedState(plan)
  LaunchedEffect(listKey, viewportState, pending.contentHashCode(), overscanRows) {
    val chunk = PerfFlags.repeaterWindow.coerceAtLeast(MIN_REPEATER_CHUNK)
    val lookahead = maxOf(chunk / 2, overscanRows)
    snapshotFlow(position).collect { (lastVisible, _) ->
      val itemsPlan = currentPlan
      for (handle in pending) {
        var lastIndex = -1
        for (i in 0 until itemsPlan.size) {
          if (itemsPlan.containerHandles[i] == handle) lastIndex = i
        }
        val more =
          when {
            lastIndex < 0 -> -1
            lastVisible + lookahead >= lastIndex -> chunk
            else -> continue
          }
        withContext(Dispatchers.Default) {
          viewportState.materializeRepeaterFromBackground(handle, more)
        }
      }
    }
  }
}

/** The fewest items [LoadWindowedRepeaters] mounts at a time. */
private const val MIN_REPEATER_CHUNK = 16

/** How many frames [scrollToUnmountedRow] waits for a lazy ScrollView to compose new rows. */
private const val REVEAL_MAX_FRAMES = 10

/**
 * Scrolls to [targetId] when it names a windowed-repeater row the window has not mounted yet, or a
 * node inside one (`#anchor`, `SCROLL_INTO_VIEW`): the core mounts up to that row plus a chunk
 * ([AetherHostState.revealIdFromBackground]), and once the lazy ScrollView has re-planned with the
 * new rows, it scrolls there as for any lazy target ([ScrollRegistry.scrollLazyToId]).
 *
 * Returns false, and does nothing, when [targetId] is mounted (or no window applies), so the caller
 * scrolls as before; true once it has taken the scroll over.
 */
internal fun scrollToUnmountedRow(
  scope: CoroutineScope,
  viewportState: AetherHostState?,
  viewportId: String,
  targetId: String,
  animated: Boolean,
  alignBlock: String,
): Boolean {
  if (viewportState == null || viewportId.isEmpty() || targetId.isEmpty()) return false
  if (PerfFlags.repeaterWindow <= 0) return false
  val vp = viewportState.getRawHandleOrZero()
  if (vp == 0L || upbFindById(vp, targetId).isValid) return false
  scope.launch {
    try {
      val chunk = PerfFlags.repeaterWindow.coerceAtLeast(MIN_REPEATER_CHUNK)
      val changed =
        withContext(Dispatchers.Default) { viewportState.revealIdFromBackground(targetId, chunk) }
      if (changed.isEmpty()) return@launch
      // The ScrollView re-plans with the new rows in a later composition; until then the stale
      // plan only knows the row's repeater.
      var found: Pair<LazyScrollTarget, Int>? = null
      var frames = 0
      while (found == null && frames < REVEAL_MAX_FRAMES) {
        withFrameNanos {}
        frames++
        found = ScrollRegistry.findLazyScrollItem(viewportId, targetId)
      }
      val (target, index) = found ?: return@launch
      ScrollRegistry.scrollLazyToId(viewportId, target, index, targetId, animated, alignBlock)
    } catch (_: Exception) {}
  }
  return true
}
