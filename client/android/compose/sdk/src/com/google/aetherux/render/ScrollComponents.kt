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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers", "DiscouragedApi")
@file:OptIn(
  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
  androidx.compose.foundation.ExperimentalFoundationApi::class,
  androidx.compose.material3.ExperimentalMaterial3Api::class,
)

package com.google.aetherux.render

import androidx.compose.foundation.gestures.ScrollableDefaults
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener

internal fun ComponentRegistry.registerScrollComponents() {
  register("SCROLL_VIEW") { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    RenderScrollViewNode(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      contentPaddingModifier = context.contentPaddingModifier,
      viewportState = context.viewportState,
      stateStore = context.stateStore,
      layoutCache = context.layoutCache,
      navigationListener = context.navigationListener,
      env = env,
    )
  }
}

@Composable
@NonRestartableComposable
internal fun RenderScrollViewNode(
  node: UpbNode,
  vp: Long,
  layoutModifier: Modifier,
  contentPaddingModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
) {
  // Edge fade (STATE_SEMANTICS.md §13) masks the whole scroll container.
  val fadeStart = node.scrollFadeStartDp(vp)
  val fadeEnd = node.scrollFadeEndDp(vp)
  val faded =
    if (fadeStart > 0f || fadeEnd > 0f) {
      val density = androidx.compose.ui.platform.LocalDensity.current
      val direction = androidx.compose.ui.platform.LocalLayoutDirection.current
      val horizontal = (node.directionStr(vp) ?: "vertical") == "horizontal"
      layoutModifier.scrollEdgeFade(
        startPx = with(density) { fadeStart.dp.toPx() },
        endPx = with(density) { fadeEnd.dp.toPx() },
        horizontal = horizontal,
        layoutDirection = direction,
      )
    } else {
      layoutModifier
    }
  val horizontal = (node.directionStr(vp) ?: "vertical") == "horizontal"
  val hasOnRefresh =
    !horizontal && node.hasActionTrigger(vp, "onRefresh", viewportState = viewportState)
  // Scroll transitions (STATE_SEMANTICS.md §13) of the content measure against this viewport.
  // Only pay for the CompositionLocalProvider + onGloballyPositioned when a descendant uses them.
  val needsScrollTransition = remember(node.handle, vp) { hasScrollTransitionDescendant(node, vp) }
  if (hasOnRefresh) {
    val isRefreshing = node.scrollRefreshing(vp)
    val nodeId = node.id(vp)
    val refreshScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val disableNestedOuter = node.upb(vp).disableNestedScrollVal(vp)
    val outerNestedConn =
      remember(disableNestedOuter) {
        if (disableNestedOuter) {
          object : NestedScrollConnection {
            override fun onPostScroll(
              consumed: Offset,
              available: Offset,
              source: NestedScrollSource,
            ): Offset = available

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity =
              available
          }
        } else {
          null
        }
      }
    val ptrMinHeightPx = remember { IntArray(1) }
    val outerPtrModifier =
      (if (outerNestedConn != null) faded.nestedScroll(outerNestedConn) else faded).layout {
        measurable,
        constraints ->
        ptrMinHeightPx[0] = constraints.minHeight
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
      }
    val innerPtrModifier =
      remember(ptrMinHeightPx) {
        Modifier.layout { measurable, constraints ->
          val minH = ptrMinHeightPx[0].coerceIn(0, constraints.maxHeight)
          val childConstraints =
            if (minH > constraints.minHeight) constraints.copy(minHeight = minH) else constraints
          val placeable = measurable.measure(childConstraints)
          layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
        }
      }
    val pullToRefreshState = rememberPullToRefreshState()
    PullToRefreshBox(
      isRefreshing = isRefreshing,
      onRefresh = {
        val currentVp = viewportState.getRawHandleOrZero().takeIf { it != 0L } ?: vp
        val liveNode =
          if (nodeId.isNotEmpty()) upbFindById(currentVp, nodeId).takeIf { it.isValid } ?: node
          else node
        if (!liveNode.scrollRefreshing(currentVp)) {
          val action =
            liveNode.findProtoAction(currentVp, "onRefresh", viewportState = viewportState)
          if (action != null) {
            handleProtoAction(
              action = action,
              stateStore = stateStore,
              scope = refreshScope,
              navigationListener = navigationListener,
              layoutCache = layoutCache,
              namespace = activeNamespace,
              context = androidContext,
              onStateChanged = onStateChanged,
              engine = engine,
              viewportState = viewportState,
              currentPath = activePath,
              actionKey = "$nodeId:onRefresh",
            )
          }
        }
      },
      state = pullToRefreshState,
      indicator = {
        PullToRefreshDefaults.Indicator(
          state = pullToRefreshState,
          isRefreshing = isRefreshing,
          modifier =
            Modifier.align(Alignment.TopCenter)
              .let { mod ->
                if (nodeId.isNotEmpty()) {
                  mod.testTag("aether_pull_refresh_indicator_$nodeId")
                } else {
                  mod
                }
              }
              .semantics {
                stateDescription = if (isRefreshing) "refreshing" else "idle"
              },
        )
      },
      modifier = outerPtrModifier,
    ) {
      RenderScrollViewNodeWithTransitions(
        node = node,
        vp = vp,
        horizontal = false,
        needsScrollTransition = needsScrollTransition,
        layoutModifier = innerPtrModifier,
        contentPaddingModifier = contentPaddingModifier,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
        hasPullToRefresh = true,
      )
    }
  } else {
    RenderScrollViewNodeWithTransitions(
      node = node,
      vp = vp,
      horizontal = horizontal,
      needsScrollTransition = needsScrollTransition,
      layoutModifier = faded,
      contentPaddingModifier = contentPaddingModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
      hasPullToRefresh = false,
    )
  }
}

@Composable
@NonRestartableComposable
private fun RenderScrollViewNodeWithTransitions(
  node: UpbNode,
  vp: Long,
  horizontal: Boolean,
  needsScrollTransition: Boolean,
  layoutModifier: Modifier,
  contentPaddingModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
  hasPullToRefresh: Boolean = false,
) {
  if (needsScrollTransition) {
    val rtl =
      androidx.compose.ui.platform.LocalLayoutDirection.current ==
        androidx.compose.ui.unit.LayoutDirection.Rtl
    val transitionViewport = remember(horizontal, rtl) { ScrollTransitionViewport(horizontal, rtl) }
    androidx.compose.runtime.CompositionLocalProvider(
      LocalScrollTransitionViewport provides transitionViewport
    ) {
      RenderScrollViewNodeContent(
        node = node,
        vp = vp,
        layoutModifier = layoutModifier.scrollTransitionViewport(transitionViewport),
        contentPaddingModifier = contentPaddingModifier,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
        hasPullToRefresh = hasPullToRefresh,
      )
    }
  } else {
    RenderScrollViewNodeContent(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      contentPaddingModifier = contentPaddingModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
      hasPullToRefresh = hasPullToRefresh,
    )
  }
}

@Composable
@NonRestartableComposable
private fun RenderScrollViewNodeContent(
  node: UpbNode,
  vp: Long,
  layoutModifier: Modifier,
  contentPaddingModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
  hasPullToRefresh: Boolean = false,
) {
  val nodeId = node.id(vp)
  val isHorizontal = (node.directionStr(vp) ?: "vertical") == "horizontal"
  val spacingVal = node.gapDp(vp, viewportState) ?: 0.dp
  val scrollItemHeight = node.upb(vp).scrollItemHeightVal(vp)
  val scrollIndicatorVisible = node.upb(vp).scrollIndicatorVisibleVal(vp) ?: true
  val disableNestedScroll = !hasPullToRefresh && node.upb(vp).disableNestedScrollVal(vp)
  val overscrollMode = node.upb(vp).scrollOverscrollModeVal(vp)
  val safeAreaScrollInsets = node.upb(vp).safeAreaScrollInsetsVal(vp)
  val initialScrollX = node.upb(vp).initialScrollXVal(vp)
  val initialScrollY = node.upb(vp).initialScrollYVal(vp)
  val density = androidx.compose.ui.platform.LocalDensity.current
  val initialScrollPx =
    with(density) {
      val initialDp = if (isHorizontal) (initialScrollX ?: 0f) else (initialScrollY ?: 0f)
      initialDp.dp.roundToPx().coerceAtLeast(0)
    }
  val nestedScrollConnection =
    remember(disableNestedScroll) {
      if (disableNestedScroll) {
        object : NestedScrollConnection {
          override fun onPostScroll(
            consumed: Offset,
            available: Offset,
            source: NestedScrollSource,
          ): Offset = available

          override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity =
            available
        }
      } else {
        null
      }
    }
  val indicatorSemanticsModifier =
    Modifier.let { mod ->
        val stateTags = buildList {
          if (!scrollIndicatorVisible) add("scrollIndicatorHidden")
          if (overscrollMode == 1) add("overscrollNever")
        }
        if (stateTags.isNotEmpty()) {
          val joined = stateTags.joinToString(",")
          mod.semantics { stateDescription = joined }
        } else {
          mod
        }
      }
      .let { mod ->
        if (nestedScrollConnection != null) mod.nestedScroll(nestedScrollConnection) else mod
      }
      .let { mod ->
        if (safeAreaScrollInsets) mod.windowInsetsPadding(WindowInsets.safeDrawing) else mod
      }
  // `scroll_item_height` is a fixed row size on every platform (layout_solver README §7 rule
  // 13; Web's `[ae-row-height]` rule). The Rust solver sizes the rows it lays out (eager Rust
  // scrolls and Rust lazy items, which do not use this modifier); every other path, including an
  // author-virtualized list's legacy `LazyColumn`, sizes them here.
  val itemSizeModifier =
    if (scrollItemHeight != null && scrollItemHeight > 0) {
      if (isHorizontal) Modifier.width(scrollItemHeight.dp)
      else Modifier.height(scrollItemHeight.dp)
    } else {
      Modifier
    }

  val isVirtualized = node.upb(vp).scrollVirtualizedVal(vp)
  val overscanRows = node.upb(vp).scrollOverscanCountVal(vp)

  val hasOnEnd = node.hasActionTrigger(vp, "onEndReached", viewportState = viewportState)
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = if (env != null) env.engine else LocalEngine.current
  val activePath = env?.activePath ?: LocalActivePath.current
  val threshold =
    if (hasOnEnd) {
      node.upb(vp).scrollEndReachedThresholdVal(vp) ?: 0.8f
    } else {
      0.8f
    }
  val isLoadingKey =
    if (hasOnEnd) {
      node.scrollIsLoadingKeyStr(vp)
    } else {
      null
    }
  val prevHasScrollContainer = env?.hasScrollContainer ?: false

  // WS9: a reused ScrollView slot starts at the top of the new route. Each scroll state below is
  // remembered under `key(scrollStateKey)`, so a new node handle yields a fresh state already at
  // 0 on its first frame, while the rest of the subtree keeps its slots.
  val scrollStateKey = node.handle

  if (isHorizontal) {
    // The core windows only vertical scrolls' repeaters, but one can turn horizontal later.
    MaterializeAllRepeaters(pendingRepeaters(node, vp, viewportState), viewportState)
    // Scroll primitives (STATE_SEMANTICS.md §13): snap, an active-item key or scroll triggers
    // need item geometry, which a LazyRow over the logical items has.
    val snapMode = node.scrollSnapMode(vp)
    val activeKey = node.scrollActiveItemStateKey(vp).ifEmpty { null }
    val scrollTriggers =
      SCROLL_VIEW_TRIGGERS.filterTo(HashSet()) {
        node.hasActionTrigger(vp, it, viewportState = viewportState)
      }
    if (
      snapMode != ScrollPrimitives.SNAP_NONE || activeKey != null || scrollTriggers.isNotEmpty()
    ) {
      RenderLogicalLazyList(
        horizontal = true,
        node = node,
        vp = vp,
        nodeId = nodeId,
        scrollStateKey = scrollStateKey,
        snapMode = snapMode,
        activeKey = activeKey,
        scrollTriggers = scrollTriggers,
        spacing = spacingVal,
        itemSizeModifier = itemSizeModifier,
        modifier =
          layoutModifier
            .fillMaxWidth()
            .then(indicatorSemanticsModifier)
            .then(contentPaddingModifier),
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
      )
    } else if (isVirtualized) {
      val listState =
        key(scrollStateKey) {
          rememberLazyListState(initialFirstVisibleItemScrollOffset = initialScrollPx)
        }
      val offsetEstimator = remember(listState) { LazyListOffsetEstimator() }
      ScrollLinkEffect(node, vp, stateStore, viewportState, onStateChanged) {
        offsetEstimator.sample(listState)
      }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, listState, viewportState) {
          ScrollRegistry.registerNodeLazyListState(
            nodeId,
            listState,
            isHorizontal = true,
            viewportState = viewportState,
          )
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      if (hasOnEnd) {
        val endReached =
          remember(node.handle) {
            derivedStateOf {
              val lastVisibleItem = listState.layoutInfo.visibleItemsInfo.lastOrNull()
              val totalItems = listState.layoutInfo.totalItemsCount
              if (lastVisibleItem != null && totalItems > 0) {
                lastVisibleItem.index >= minOf((totalItems * threshold).toInt(), totalItems - 1)
              } else {
                false
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }

      val childCount = node.childCount(vp)
      var hasDirectEachChild = false
      for (i in 0 until childCount) {
        val child = node.child(vp, i)
        if (child.nodeTypeVal(vp) == ClientNodeType.EACH) {
          hasDirectEachChild = true
          // Observe the repeater's per-node structural version so LazyRow recomposes its item
          // list when `applyDataUpdate` expands or filters the repeater's children.
          rememberNodeVersion(viewportState, child).intValue
        }
      }
      val resolvedSpacing =
        if (spacingVal == 0.dp && childCount == 1 && hasDirectEachChild) {
          node.child(vp, 0).gapDp(vp, viewportState) ?: 0.dp
        } else {
          spacingVal
        }
      // Each lazy item is its own bounds root (§17.7).
      val boundsRoot = remember(node.handle) { BoundsRoot(lazyList = true) }
      CompositionLocalProvider(
        LocalBoundsRoot provides boundsRoot,
        LocalBoundsAncestorOffset provides null,
      ) {
        LazyRow(
          state = listState,
          modifier =
            layoutModifier
              .fillMaxWidth()
              .then(indicatorSemanticsModifier)
              .then(contentPaddingModifier)
              .then(boundsRoot.modifier),
          horizontalArrangement = Arrangement.spacedBy(resolvedSpacing),
          verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        ) {
          emitVirtualizedScrollViewItems(
            vp = vp,
            scrollViewNode = node,
            childCount = childCount,
            hasDirectEachChild = hasDirectEachChild,
            itemSizeModifier = itemSizeModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
        }
      }
    } else {
      val scrollState = key(scrollStateKey) { rememberScrollState(initial = initialScrollPx) }
      ScrollLinkEffect(node, vp, stateStore, viewportState, onStateChanged) {
        scrollState.value.toFloat() to scrollState.maxValue.toFloat()
      }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, scrollState, viewportState) {
          ScrollRegistry.registerNodeScrollState(
            nodeId,
            scrollState,
            isHorizontal = true,
            viewportState = viewportState,
          )
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      if (hasOnEnd) {
        val endReached =
          remember(node.handle) {
            derivedStateOf {
              val maxValue = scrollState.maxValue
              if (maxValue > 0) {
                scrollState.value >= (maxValue * threshold).toInt()
              } else {
                false
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }

      val viewportMain = remember(node.handle) { ScrollViewportMain(horizontal = true) }
      viewportMain.paddingMainDp = scrollPaddingMainDp(node, vp, viewportState, horizontal = true)
      // The scrolled content is the bounds root of `BOUNDS_ORIGIN_ROOT` tracks (§17.7).
      val boundsRoot = remember(node.handle) { BoundsRoot() }
      CompositionLocalProvider(
        LocalBoundsRoot provides boundsRoot,
        LocalBoundsAncestorOffset provides null,
      ) {
        Layout(
          modifier =
            layoutModifier
              .fillMaxWidth()
              .then(indicatorSemanticsModifier)
              .onPlaced { coordinates ->
                ScrollRegistry.registerScrollViewCoordinates(
                  ScrollRegistry.idFor(viewportState),
                  coordinates,
                )
              }
              .then(viewportMain.captureModifier)
              .horizontalScroll(scrollState)
              .then(boundsRoot.modifier)
              .then(contentPaddingModifier),
          measurePolicy = rememberScrollFlexPolicy(node, vp, true, spacingVal, viewportMain),
          content = {
            node.forEachChild(vp) { child ->
              observeFlexItemChanges(child, child.renderFlags(vp), viewportState)
              RenderComposeNodeSingleLean(
                node = child,
                viewportState = viewportState,
                stateStore = stateStore,
                modifier = scrollItemModifier(child, vp, true, viewportState, itemSizeModifier),
                parentHandle = node.handle,
                layoutCache = layoutCache,
                navigationListener = navigationListener,
                env = env,
              )
            }
          },
        )
      }
    }
  } else {
    val lazyByDefault = PerfFlags.lazyScrollByDefault
    // A LazyColumn measured with an unbounded height throws, so under an eager vertical scroll
    // (or a lazy list item) only a ScrollView with its own height bound may be lazy.
    val mustStayEager =
      lazyByDefault &&
        LocalInUnboundedVerticalScroll.current &&
        !hasBoundedHeight(node, vp, viewportState)
    // Scroll primitives (§13) on a vertical scroll: a LazyColumn over the logical items, unless
    // the scroll must stay eager (a LazyColumn cannot measure an unbounded height).
    val vSnapMode = node.scrollSnapMode(vp)
    val vActiveKey = node.scrollActiveItemStateKey(vp).ifEmpty { null }
    val vTriggers =
      SCROLL_VIEW_TRIGGERS.filterTo(HashSet()) {
        node.hasActionTrigger(vp, it, viewportState = viewportState)
      }
    val vPrimitives =
      vSnapMode != ScrollPrimitives.SNAP_NONE || vActiveKey != null || vTriggers.isNotEmpty()
    val vCanBeLazy =
      !(LocalInUnboundedVerticalScroll.current && !hasBoundedHeight(node, vp, viewportState))
    if (vPrimitives && vCanBeLazy) {
      MaterializeAllRepeaters(pendingRepeaters(node, vp, viewportState), viewportState)
      RenderLogicalLazyList(
        horizontal = false,
        node = node,
        vp = vp,
        nodeId = nodeId,
        scrollStateKey = scrollStateKey,
        snapMode = vSnapMode,
        activeKey = vActiveKey,
        scrollTriggers = vTriggers,
        spacing = spacingVal,
        itemSizeModifier = itemSizeModifier,
        modifier =
          layoutModifier
            .fillMaxWidth()
            .then(indicatorSemanticsModifier)
            .then(contentPaddingModifier),
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
      )
      return
    }
    val lazyPlan =
      if (lazyByDefault && !mustStayEager) {
        rememberLazyScrollPlan(node, vp, isVirtualized, viewportState, env)
      } else {
        null
      }
    // Repeaters the core mounted only a window of (`PerfFlags.repeaterWindow`): the lazy
    // list mounts more as it scrolls; any other rendering shows every item, so mounts them all.
    val pendingRepeaters = pendingRepeaters(node, vp, viewportState)
    if (lazyPlan == null) MaterializeAllRepeaters(pendingRepeaters, viewportState)
    // Read per composition, not remembered: flipping it swaps the list container.
    // Pull-to-refresh routes through `LazyColumn` so Material 3 `PullToRefreshBox` always
    // receives Compose nested-scroll overscroll deltas.
    if (
      !hasPullToRefresh &&
        lazyPlan != null &&
        PerfFlags.flatCanvasLists &&
        lazyPlan.isFlatCanvasEligible(vp, isVirtualized, pendingRepeaters.isNotEmpty())
    ) {
      // Flat canvas list host (option B): the same plan in a RecyclerView. See FlatCanvasHost.kt.
      val flatState = key(scrollStateKey) { remember { FlatListState() } }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, flatState, viewportState) {
          ScrollRegistry.registerNodeFlatListState(nodeId, flatState, viewportState)
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      val lazyTarget = remember(flatState) { LazyScrollTarget(state = null, flat = flatState) }
      lazyTarget.plan = lazyPlan
      lazyTarget.vp = vp
      LoadWindowedRepeaters(flatState, lazyPlan, pendingRepeaters, viewportState, overscanRows)
      val viewportId = env?.scrollViewportId ?: ScrollRegistry.idFor(viewportState)
      ScrollRegistry.registerLazyScrollTarget(viewportId, lazyTarget)
      env?.hasScrollContainer = true
      DisposableEffect(viewportId, lazyTarget) {
        ScrollRegistry.registerLazyScrollTarget(viewportId, lazyTarget)
        onDispose { ScrollRegistry.unregisterLazyScrollTarget(viewportId, lazyTarget) }
      }
      if (hasOnEnd) {
        // Same thresholds as the LazyColumn branch below, read from the RecyclerView's state.
        val hasPendingRepeaters = pendingRepeaters.isNotEmpty()
        val endReached =
          remember(node.handle, isVirtualized, threshold, hasPendingRepeaters) {
            derivedStateOf {
              flatState.observeScrollState()
              val lastVisible = flatState.lastVisibleIndex
              val totalItems = flatState.totalItems
              if (hasPendingRepeaters || lastVisible < 0 || totalItems <= 0) {
                false
              } else if (isVirtualized) {
                lastVisible >= minOf((totalItems * threshold).toInt(), totalItems - 1)
              } else {
                lastVisible >= totalItems - 1 && flatState.canScrollBackward
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }
      val lazyItemModifier = if (isVirtualized) itemSizeModifier else Modifier
      // Each row is its own bounds root (§17.7); rows composed in their own owner measure in it.
      val boundsRoot = remember(node.handle) { BoundsRoot(lazyList = true) }
      CompositionLocalProvider(
        LocalBoundsRoot provides boundsRoot,
        LocalBoundsAncestorOffset provides null,
      ) {
        FlatRecyclerList(
          plan = lazyPlan,
          vp = vp,
          state = flatState,
          overscanRows = overscanRows,
          modifier =
            layoutModifier
              .fillMaxWidth()
              .then(indicatorSemanticsModifier)
              .onPlaced { lazyTarget.coordinates = it }
              .then(boundsRoot.modifier),
          viewportState = viewportState,
          layoutCache = layoutCache,
          itemContent = { itemPlan, idx, itemVp, itemEnv ->
            LazyScrollPlanItem(
              plan = itemPlan,
              idx = idx,
              vp = itemVp,
              extraItemModifier = lazyItemModifier,
              viewportState = viewportState,
              stateStore = stateStore,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
              env = itemEnv ?: env,
            )
          },
          actionEnv =
            rememberFlatActionEnv(viewportState, stateStore, layoutCache, navigationListener),
          hybridContent = { h, parentH, _, mountEnv ->
            RenderComposeNodeSingleLean(
              node = UpbNode(h),
              viewportState = viewportState,
              stateStore = stateStore,
              modifier = Modifier.fillMaxSize(),
              layoutCache = layoutCache,
              parentHandle = parentH,
              navigationListener = navigationListener,
              env = mountEnv ?: env,
            )
          },
        )
      }
    } else if (lazyPlan != null) {
      // WS3: prefetch further ahead for heavy items. The window is remembered once per
      // ScrollView and resized in place, since the list state keeps its window for life.
      // The flag is read once too: flipping it mid-scroll would otherwise move the state to
      // the other `rememberLazyListState` call and reset the scroll position.
      val weightedPrefetch = remember { PerfFlags.weightedPrefetch }
      val cacheWindow = remember { WeightedCacheWindow(PREFETCH_MIN_AHEAD, PREFETCH_MIN_BEHIND) }
      val fixedRowPx =
        with(density) {
          if (scrollItemHeight != null && scrollItemHeight > 0) scrollItemHeight.dp.roundToPx()
          else null
        }
      val defaultRowPx = with(density) { 48.dp.roundToPx() }
      cacheWindow.minOverscanPx = overscanWindowPx(overscanRows, fixedRowPx, defaultRowPx)
      if (weightedPrefetch) {
        val meanWeight = lazyPlan.meanWeight(vp)
        cacheWindow.aheadFraction = weightedPrefetchAheadFraction(meanWeight)
        cacheWindow.behindFraction = weightedPrefetchBehindFraction(meanWeight)
      }
      val listState =
        key(scrollStateKey) {
          rememberLazyListState(initialFirstVisibleItemScrollOffset = initialScrollPx)
        }
      val offsetEstimator = remember(listState) { LazyListOffsetEstimator() }
      ScrollLinkEffect(node, vp, stateStore, viewportState, onStateChanged) {
        offsetEstimator.sample(listState)
      }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, listState, viewportState) {
          ScrollRegistry.registerNodeLazyListState(
            nodeId,
            listState,
            isHorizontal = false,
            viewportState = viewportState,
          )
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      // Scroll-to-id target: maps an id anywhere inside an item to that item's index, so a
      // target that is not composed yet can still be scrolled to.
      val lazyTarget = remember(listState) { LazyScrollTarget(listState) }
      lazyTarget.plan = lazyPlan
      lazyTarget.vp = vp
      // Before the list measures this plan: see reanchorIfFirstVisibleItemMoved.
      SideEffect { reanchorIfFirstVisibleItemMoved(listState, lazyPlan, vp) }
      LoadWindowedRepeaters(listState, lazyPlan, pendingRepeaters, viewportState, overscanRows)
      val viewportId = env?.scrollViewportId ?: ScrollRegistry.idFor(viewportState)
      ScrollRegistry.registerLazyScrollTarget(viewportId, lazyTarget)
      env?.hasScrollContainer = true
      DisposableEffect(viewportId, lazyTarget) {
        ScrollRegistry.registerLazyScrollTarget(viewportId, lazyTarget)
        onDispose { ScrollRegistry.unregisterLazyScrollTarget(viewportId, lazyTarget) }
      }
      if (hasOnEnd) {
        // Author-virtualized lists fire at the item-index threshold even when the first page is
        // shorter than the viewport; auto-lazy lists fire at the last item only once the list
        // has scrolled, matching the eager Column (whose `maxValue` is 0 when content fits).
        // Never while a repeater still has unmounted items: the list has not really ended.
        val hasPendingRepeaters = pendingRepeaters.isNotEmpty()
        val endReached =
          remember(node.handle, isVirtualized, threshold, hasPendingRepeaters) {
            derivedStateOf {
              val info = listState.layoutInfo
              val lastVisible = info.visibleItemsInfo.lastOrNull()
              val totalItems = info.totalItemsCount
              if (hasPendingRepeaters || lastVisible == null || totalItems <= 0) {
                false
              } else if (isVirtualized) {
                lastVisible.index >= minOf((totalItems * threshold).toInt(), totalItems - 1)
              } else {
                lastVisible.index >= totalItems - 1 &&
                  (listState.canScrollForward || listState.canScrollBackward) &&
                  listState.canScrollBackward
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }

      // `scroll_item_height` sized every item of the author-virtualized list; keep that for an
      // author-virtualized ScrollView, while a default-lazy one lays out like the eager Column.
      val lazyItemModifier = if (isVirtualized) itemSizeModifier else Modifier
      // Each lazy item is its own bounds root (§17.7).
      val boundsRoot = remember(node.handle) { BoundsRoot(lazyList = true) }
      CompositionLocalProvider(
        LocalInUnboundedVerticalScroll provides true,
        LocalBoundsRoot provides boundsRoot,
        LocalBoundsAncestorOffset provides null,
      ) {
        LazyColumn(
          state = listState,
          modifier =
            layoutModifier
              .fillMaxWidth()
              .then(indicatorSemanticsModifier)
              .onPlaced { lazyTarget.coordinates = it }
              .then(boundsRoot.modifier),
          contentPadding = lazyPlan.contentPadding,
        ) {
          emitLazyScrollPlanItems(
            plan = lazyPlan,
            vp = vp,
            extraItemModifier = lazyItemModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
        }
      }
    } else if (isVirtualized && !mustStayEager) {
      val listState =
        key(scrollStateKey) {
          rememberLazyListState(initialFirstVisibleItemScrollOffset = initialScrollPx)
        }
      val offsetEstimator = remember(listState) { LazyListOffsetEstimator() }
      ScrollLinkEffect(node, vp, stateStore, viewportState, onStateChanged) {
        offsetEstimator.sample(listState)
      }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, listState, viewportState) {
          ScrollRegistry.registerNodeLazyListState(
            nodeId,
            listState,
            isHorizontal = false,
            viewportState = viewportState,
          )
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      if (hasOnEnd) {
        val endReached =
          remember(node.handle) {
            derivedStateOf {
              val lastVisibleItem = listState.layoutInfo.visibleItemsInfo.lastOrNull()
              val totalItems = listState.layoutInfo.totalItemsCount
              if (lastVisibleItem != null && totalItems > 0) {
                lastVisibleItem.index >= minOf((totalItems * threshold).toInt(), totalItems - 1)
              } else {
                false
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }

      val childCount = node.childCount(vp)
      var hasDirectEachChild = false
      for (i in 0 until childCount) {
        val child = node.child(vp, i)
        if (child.nodeTypeVal(vp) == ClientNodeType.EACH) {
          hasDirectEachChild = true
          // Observe the repeater's per-node structural version so LazyColumn recomposes its
          // item list when `applyDataUpdate` expands or filters the repeater's children.
          rememberNodeVersion(viewportState, child).intValue
        }
      }
      val resolvedSpacing =
        if (spacingVal == 0.dp && childCount == 1 && hasDirectEachChild) {
          node.child(vp, 0).gapDp(vp, viewportState) ?: 0.dp
        } else {
          spacingVal
        }
      // Each lazy item is its own bounds root (§17.7).
      val boundsRoot = remember(node.handle) { BoundsRoot(lazyList = true) }
      CompositionLocalProvider(
        LocalBoundsRoot provides boundsRoot,
        LocalBoundsAncestorOffset provides null,
      ) {
        LazyColumn(
          state = listState,
          modifier =
            layoutModifier
              .fillMaxWidth()
              .then(indicatorSemanticsModifier)
              .then(contentPaddingModifier)
              .then(boundsRoot.modifier),
          verticalArrangement = Arrangement.spacedBy(resolvedSpacing),
        ) {
          emitVirtualizedScrollViewItems(
            vp = vp,
            scrollViewNode = node,
            childCount = childCount,
            hasDirectEachChild = hasDirectEachChild,
            itemSizeModifier = itemSizeModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
        }
      }
    } else {
      val scrollState = key(scrollStateKey) { rememberScrollState(initial = initialScrollPx) }
      ScrollLinkEffect(node, vp, stateStore, viewportState, onStateChanged) {
        scrollState.value.toFloat() to scrollState.maxValue.toFloat()
      }
      if (nodeId.isNotEmpty()) {
        DisposableEffect(nodeId, scrollState, viewportState) {
          ScrollRegistry.registerNodeScrollState(
            nodeId,
            scrollState,
            isHorizontal = false,
            viewportState = viewportState,
          )
          onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
        }
      }
      if (hasOnEnd) {
        val endReached =
          remember(node.handle) {
            derivedStateOf {
              val maxValue = scrollState.maxValue
              if (maxValue > 0) {
                scrollState.value >= (maxValue * threshold).toInt()
              } else {
                false
              }
            }
          }

        LaunchedEffect(endReached.value, node.handle) {
          if (endReached.value) {
            val isLoading =
              if (isLoadingKey != null) {
                stateStore.getState(isLoadingKey) == "true"
              } else {
                false
              }
            if (!isLoading) {
              val onEnd = node.findProtoAction(vp, "onEndReached", viewportState = viewportState)
              if (onEnd != null) {
                handleProtoAction(
                  action = onEnd,
                  stateStore = stateStore,
                  scope = this,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onEndReached",
                )
              }
            }
          }
        }
      }

      val viewportId = env?.scrollViewportId ?: ScrollRegistry.idFor(viewportState)
      ScrollRegistry.registerScrollState(viewportId, scrollState)
      env?.hasScrollContainer = true
      DisposableEffect(viewportId, scrollState) {
        ScrollRegistry.registerScrollState(viewportId, scrollState)
        onDispose { ScrollRegistry.unregisterScrollState(viewportId, scrollState) }
      }
      val viewportMain = remember(node.handle) { ScrollViewportMain(horizontal = false) }
      // The scrolled content is the bounds root of `BOUNDS_ORIGIN_ROOT` tracks (§17.7).
      val boundsRoot = remember(node.handle) { BoundsRoot() }
      val scrollModifier =
        layoutModifier
          .fillMaxWidth()
          .onPlaced { coordinates ->
            ScrollRegistry.registerScrollViewCoordinates(viewportId, coordinates)
          }
          .then(viewportMain.captureModifier)
          .verticalScroll(scrollState)
          .then(boundsRoot.modifier)
          .then(contentPaddingModifier)
      val lean = PerfFlags.leanComposeNode
      val canFlattenScrollStack =
        PerfFlags.flattenBoxStack &&
          if (lean && env != null && !env.hasCustomComponentOverrides) {
            true
          } else {
            !ComponentRegistry.hasCustomOverride("STACK") &&
              viewportState.runtimeScope.componentOverrides.keys.none {
                it.equals("STACK", ignoreCase = true)
              }
          }
      val soleChild =
        if (canFlattenScrollStack && node.childCount(vp) == 1) node.child(vp, 0) else null
      val soleFlags = soleChild?.renderFlags(vp) ?: 0L
      if (soleChild != null && (soleFlags and RENDER_FLAG_FLATTENABLE) != 0L) {
        if (lean) {
          if ((soleFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
            rememberNodeVersion(viewportState, soleChild).intValue
          }
        } else if (soleChild.id(vp).isNotEmpty()) {
          rememberNodeVersion(viewportState, soleChild).intValue
        }
        val flattenedContent: @Composable () -> Unit = {
          RenderStackNodeLayout(
            node = soleChild,
            vp = vp,
            renderFlags = soleFlags,
            layoutModifier = scrollModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
            alreadyFillsWidth = true,
          )
        }
        CompositionLocalProvider(
          LocalInUnboundedVerticalScroll provides
            (lazyByDefault || LocalInUnboundedVerticalScroll.current),
          LocalBoundsRoot provides boundsRoot,
          LocalBoundsAncestorOffset provides null,
          content = flattenedContent,
        )
      } else {
        viewportMain.paddingMainDp =
          scrollPaddingMainDp(node, vp, viewportState, horizontal = false)
        Layout(
          modifier = scrollModifier,
          measurePolicy = rememberScrollFlexPolicy(node, vp, false, spacingVal, viewportMain),
          content = {
            val children: @Composable () -> Unit = {
              node.forEachChild(vp) { child ->
                observeFlexItemChanges(child, child.renderFlags(vp), viewportState)
                RenderComposeNodeSingleLean(
                  node = child,
                  viewportState = viewportState,
                  stateStore = stateStore,
                  modifier = scrollItemModifier(child, vp, false, viewportState, Modifier),
                  parentHandle = node.handle,
                  layoutCache = layoutCache,
                  navigationListener = navigationListener,
                  env = env,
                )
              }
            }
            CompositionLocalProvider(
              LocalInUnboundedVerticalScroll provides
                (lazyByDefault || LocalInUnboundedVerticalScroll.current),
              LocalBoundsRoot provides boundsRoot,
              LocalBoundsAncestorOffset provides null,
              content = children,
            )
          },
        )
      }
    }
  }
  env?.hasScrollContainer = prevHasScrollContainer
}

/**
 * The [LazyScrollPlan] a vertical ScrollView should render lazily with, or null to keep the eager
 * (or author-virtualized) path. Only called while [PerfFlags.lazyScrollByDefault] is on.
 *
 * Lazy is chosen when the plan exists ([planLazyScrollItems] can reproduce the eager layout) and
 * either the author asked for `virtualized` or it has at least [PerfFlags.lazyScrollMinItems]
 * items. An explicit `virtualized: "false"` component prop forces eager; the typed
 * `scroll_virtualized` field is a proto3 bool without presence, so it cannot express "off" and
 * unset reads the same as false. Once lazy, a ScrollView stays lazy while it stays eligible, so an
 * update that shrinks the list does not reset its scroll position by swapping containers.
 */
@Composable
private fun rememberLazyScrollPlan(
  node: UpbNode,
  vp: Long,
  isVirtualized: Boolean,
  viewportState: AetherHostState,
  env: LeanRenderEnv? = null,
): LazyScrollPlan? {
  val wasLazy = remember(node.handle) { BooleanArray(1) }
  if (!isVirtualized && isVirtualizedExplicitlyOff(node, vp)) return null
  val localVpState = if (env != null) viewportState else LocalViewportState.current
  val plan =
    planLazyScrollItems(vp, node, viewportState, localVpState, isVirtualized) ?: return null
  val lazy = isVirtualized || wasLazy[0] || plan.size >= PerfFlags.lazyScrollMinItems
  if (!lazy) return null
  wasLazy[0] = true
  return plan
}

private fun isVirtualizedExplicitlyOff(node: UpbNode, vp: Long): Boolean =
  node.upb(vp).scrollVirtualizedExplicitlyOffVal(vp)

/**
 * Emits [plan]'s items into a `LazyColumn`, keyed by [LazyScrollPlan.keyAt] with the item's
 * structural fingerprint as `contentType` ([LazyScrollPlan.contentTypeAt]; placeholders, which
 * stand for an empty spliced EACH, get their own type). Each item renders with its container as
 * parent, [LazyScrollItemGap] for top spacing, and [lazyScrollItemModifier] so it lays out exactly
 * as in the eager Column; [extraItemModifier] follows it (the author-virtualized item size).
 */
private fun LazyListScope.emitLazyScrollPlanItems(
  plan: LazyScrollPlan,
  vp: Long,
  extraItemModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
) {
  items(
    count = plan.size,
    key = { idx -> plan.keyAt(vp, idx) },
    contentType = { idx -> plan.contentTypeAt(vp, idx, LAZY_PLACEHOLDER_CONTENT_TYPE) },
  ) { idx ->
    LazyScrollPlanItem(
      plan = plan,
      idx = idx,
      vp = vp,
      extraItemModifier = extraItemModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
      itemScope = this,
    )
  }
}

/**
 * Item [idx] of [plan]: its top gap and its node, laid out as in the eager Column. The body of
 * every [emitLazyScrollPlanItems] item, and of every flat canvas list holder ([FlatRecyclerList])
 * until flat painters exist.
 */
@Composable
@NonRestartableComposable
internal fun LazyScrollPlanItem(
  plan: LazyScrollPlan,
  idx: Int,
  vp: Long,
  extraItemModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
  itemScope: LazyItemScope? = null,
) {
  if (plan.placeholders[idx]) {
    val gap = plan.topGapsDp[idx]
    if (gap > 0f) Spacer(Modifier.height(gap.dp))
  } else {
    val gap = plan.topGapsDp[idx]
    // The item's move within the list (§17.7), when it has root-origin X/Y tracks.
    val boundsItem =
      if (itemScope != null) {
        with(itemScope) {
          boundsItemModifier(
            UpbNode(plan.itemHandles[idx]),
            vp,
            idx,
            stateStore,
            viewportState,
            navigationListener,
            layoutCache,
          )
        }
      } else {
        Modifier
      }
    // WS6: an item that always lays out non-empty takes its gap as padding, one layout node
    // fewer than the measuring wrapper (which exists so an empty item takes no gap).
    val gapAsPadding = gap > 0f && plan.guaranteedNonEmptyAt(vp, idx)
    if (gap <= 0f || gapAsPadding) {
      val prev = env?.hasScrollContainer ?: false
      env?.hasScrollContainer = true
      val itemModifier =
        lazyScrollItemModifier(plan, idx, vp, viewportState)
          .then(extraItemModifier)
          .then(boundsItem)
      RenderComposeNodeSingleLean(
        node = UpbNode(plan.itemHandles[idx]),
        viewportState = viewportState,
        stateStore = stateStore,
        modifier =
          if (gapAsPadding) Modifier.padding(top = gap.dp).then(itemModifier) else itemModifier,
        parentHandle = plan.containerHandles[idx],
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
      )
      env?.hasScrollContainer = prev
    } else {
      LazyScrollItemGap(gap, modifier = boundsItem) {
        val prev = env?.hasScrollContainer ?: false
        env?.hasScrollContainer = true
        val itemModifier =
          lazyScrollItemModifier(plan, idx, vp, viewportState).then(extraItemModifier)
        RenderComposeNodeSingleLean(
          node = UpbNode(plan.itemHandles[idx]),
          viewportState = viewportState,
          stateStore = stateStore,
          modifier = itemModifier,
          parentHandle = plan.containerHandles[idx],
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          env = env,
        )
        env?.hasScrollContainer = prev
      }
    }
  }
}

/** `contentType` of an empty-EACH placeholder; never a `NodeType` wire value. */
private const val LAZY_PLACEHOLDER_CONTENT_TYPE = -1

/**
 * A ScrollView with scroll primitives (STATE_SEMANTICS.md §13): a LazyRow / LazyColumn whose lazy
 * items are exactly the logical items ([scrollLogicalItems]), so index scroll, snap and the active
 * item all count the same items as the other clients. A single wrapper STACK is unwrapped: its gap
 * becomes the row's spacing and its padding the row's content padding (its background is not
 * drawn).
 */
@Composable
private fun RenderLogicalLazyList(
  horizontal: Boolean,
  node: UpbNode,
  vp: Long,
  nodeId: String,
  scrollStateKey: Long,
  snapMode: Int,
  activeKey: String?,
  scrollTriggers: Set<String>,
  spacing: Dp,
  itemSizeModifier: Modifier,
  modifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
) {
  // Observe the repeaters' structural versions so the item list follows data updates.
  var container = node
  // The wrapper `scrollLogicalItems` unwraps: a plain STACK only.
  if (node.childCount(vp) == 1 && node.child(vp, 0).nodeTypeVal(vp) == ClientNodeType.STACK) {
    container = node.child(vp, 0)
  }
  container.forEachChild(vp) { c ->
    if (c.nodeTypeVal(vp) == ClientNodeType.EACH) rememberNodeVersion(viewportState, c).intValue
  }
  val items = scrollLogicalItems(vp, node)
  val resolvedSpacing =
    if (spacing != 0.dp) {
      spacing
    } else if (container != node) {
      container.gapDp(vp, viewportState) ?: 0.dp
    } else if (items.isNotEmpty() && items[0].second != node.handle) {
      // Spliced repeater rows use the repeater's gap, as the virtualized path does.
      UpbNode(items[0].second).gapDp(vp, viewportState) ?: 0.dp
    } else {
      0.dp
    }

  val listState = key(scrollStateKey) { rememberLazyListState() }
  val offsetEstimator = remember(listState) { LazyListOffsetEstimator() }
  ScrollLinkEffect(
    node,
    vp,
    stateStore,
    viewportState,
    if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current,
  ) {
    offsetEstimator.sample(listState)
  }
  if (nodeId.isNotEmpty()) {
    DisposableEffect(nodeId, listState, viewportState) {
      ScrollRegistry.registerNodeLazyListState(
        nodeId,
        listState,
        isHorizontal = horizontal,
        viewportState = viewportState,
      )
      onDispose { ScrollRegistry.unregisterNodeScrollTarget(nodeId, viewportState) }
    }
  }
  val controller = remember(listState, snapMode) { lazyListItemController(listState, snapMode) }
  RegisterScrollItemController(viewportState, nodeId, controller)

  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = if (env != null) env.engine else LocalEngine.current
  val activePath = env?.activePath ?: LocalActivePath.current
  val scope = rememberCoroutineScope()
  ObserveScrollView(
    state = listState,
    interactionSource = listState.interactionSource,
    geometry = remember(listState, horizontal) { lazyListGeometry(listState, horizontal) },
    snapMode = snapMode,
    activeKey = activeKey,
    triggers = scrollTriggers,
    controller = controller,
    writeActive = { index ->
      if (activeKey != null) {
        stateStore.writeGatedState(
          activeKey,
          index.toString(),
          StateWriteSource.LAYOUT_COMMAND,
          viewportState.isTrusted,
        )
        onStateChanged?.invoke()
      }
    },
    dispatch = { trigger, event ->
      val action = node.findProtoAction(vp, trigger, viewportState = viewportState)
      if (action != null) {
        handleProtoAction(
          action = action,
          stateStore = stateStore,
          scope = scope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = activeNamespace,
          context = androidContext,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = viewportState,
          currentPath = activePath,
          actionKey = "$nodeId:$trigger",
          userInitiated = false,
          event = event,
        )
      }
    },
  )

  val flingBehavior =
    if (snapMode != ScrollPrimitives.SNAP_NONE) {
      val deceleration = node.scrollSnapDeceleration(vp)
      val provider =
        remember(listState, snapMode, deceleration) {
          scrollSnapLayoutInfoProvider(listState, snapMode, deceleration)
        }
      rememberSnapFlingBehavior(snapLayoutInfoProvider = provider)
    } else {
      ScrollableDefaults.flingBehavior()
    }
  // An unwrapped wrapper STACK's padding becomes the row's content padding (§13).
  val wrapperPadding =
    if (container != node) {
      container.paddingInsets(vp, viewportState)?.let { p ->
        fun d(e: TypedEdge?): Dp = e?.dp ?: 0.dp
        androidx.compose.foundation.layout.PaddingValues(
          start = d(p.start ?: p.left),
          top = d(p.top),
          end = d(p.end ?: p.right),
          bottom = d(p.bottom),
        )
      }
    } else {
      null
    } ?: androidx.compose.foundation.layout.PaddingValues(0.dp)
  val emitItems: LazyListScope.() -> Unit = {
    items(count = items.size, key = { idx -> items[idx].first.handle }) { idx ->
      val (child, parentHandle) = items[idx]
      val prev = env?.hasScrollContainer ?: false
      env?.hasScrollContainer = true
      RenderComposeNodeSingleLean(
        node = child,
        viewportState = viewportState,
        stateStore = stateStore,
        modifier =
          itemSizeModifier.then(
            boundsItemModifier(
              child,
              vp,
              idx,
              stateStore,
              viewportState,
              navigationListener,
              layoutCache,
            )
          ),
        parentHandle = parentHandle,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
      )
      env?.hasScrollContainer = prev
    }
  }
  // Each lazy item is its own bounds root (§17.7).
  val boundsRoot = remember(node.handle) { BoundsRoot(lazyList = true) }
  if (horizontal) {
    CompositionLocalProvider(
      LocalBoundsRoot provides boundsRoot,
      LocalBoundsAncestorOffset provides null,
    ) {
      LazyRow(
        state = listState,
        modifier = modifier.then(boundsRoot.modifier),
        contentPadding = wrapperPadding,
        horizontalArrangement = Arrangement.spacedBy(resolvedSpacing),
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        flingBehavior = flingBehavior,
        content = emitItems,
      )
    }
  } else {
    CompositionLocalProvider(
      LocalInUnboundedVerticalScroll provides true,
      LocalBoundsRoot provides boundsRoot,
      LocalBoundsAncestorOffset provides null,
    ) {
      LazyColumn(
        state = listState,
        modifier = modifier.then(boundsRoot.modifier),
        contentPadding = wrapperPadding,
        verticalArrangement = Arrangement.spacedBy(resolvedSpacing),
        flingBehavior = flingBehavior,
        content = emitItems,
      )
    }
  }
}

/**
 * Emits virtualized items into a `LazyColumn` or `LazyRow`, providing both `key` (UPB node handle)
 * and `contentType` (the item's structural fingerprint, see [LazySiblingContentTypes]) for
 * subcomposition slot reuse.
 *
 * When a virtualized `ScrollView` contains a direct `Each` repeater child, its expanded instances
 * are flattened directly into the `LazyListScope` so each repeated item is lazily composed rather
 * than eagerly materialized inside a single non-lazy `Column`/`Row` item.
 */
private fun LazyListScope.emitVirtualizedScrollViewItems(
  vp: Long,
  scrollViewNode: UpbNode,
  childCount: Int,
  hasDirectEachChild: Boolean,
  itemSizeModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
) {
  if (!hasDirectEachChild) {
    val contentTypes =
      LazySiblingContentTypes(vp, childCount) { idx -> scrollViewNode.child(vp, idx).handle }
    items(
      count = childCount,
      key = { idx -> scrollViewNode.child(vp, idx).handle },
      contentType = { idx -> contentTypes.at(idx) },
    ) { idx ->
      val child = scrollViewNode.child(vp, idx)
      val prev = env?.hasScrollContainer ?: false
      env?.hasScrollContainer = true
      RenderComposeNodeSingleLean(
        node = child,
        viewportState = viewportState,
        stateStore = stateStore,
        modifier =
          itemSizeModifier.then(
            boundsItemModifier(
              child,
              vp,
              idx,
              stateStore,
              viewportState,
              navigationListener,
              layoutCache,
            )
          ),
        parentHandle = scrollViewNode.handle,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
      )
      env?.hasScrollContainer = prev
    }
    return
  }

  val childTypes =
    LazySiblingContentTypes(vp, childCount) { idx -> scrollViewNode.child(vp, idx).handle }
  for (i in 0 until childCount) {
    val child = scrollViewNode.child(vp, i)
    if (child.nodeTypeVal(vp) == ClientNodeType.EACH) {
      val eachChildCount = child.childCount(vp)
      val instanceTypes =
        LazySiblingContentTypes(vp, eachChildCount) { subIdx -> child.child(vp, subIdx).handle }
      items(
        count = eachChildCount,
        key = { subIdx -> child.child(vp, subIdx).handle },
        contentType = { subIdx -> instanceTypes.at(subIdx) },
      ) { subIdx ->
        val subChild = child.child(vp, subIdx)
        val prev = env?.hasScrollContainer ?: false
        env?.hasScrollContainer = true
        RenderComposeNodeSingleLean(
          node = subChild,
          viewportState = viewportState,
          stateStore = stateStore,
          modifier =
            itemSizeModifier.then(
              boundsItemModifier(
                subChild,
                vp,
                subIdx,
                stateStore,
                viewportState,
                navigationListener,
                layoutCache,
              )
            ),
          parentHandle = child.handle,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          env = env,
        )
        env?.hasScrollContainer = prev
      }
    } else {
      item(key = child.handle, contentType = childTypes.at(i)) {
        val prev = env?.hasScrollContainer ?: false
        env?.hasScrollContainer = true
        RenderComposeNodeSingleLean(
          node = child,
          viewportState = viewportState,
          stateStore = stateStore,
          modifier =
            itemSizeModifier.then(
              boundsItemModifier(
                child,
                vp,
                i,
                stateStore,
                viewportState,
                navigationListener,
                layoutCache,
              )
            ),
          parentHandle = scrollViewNode.handle,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          env = env,
        )
        env?.hasScrollContainer = prev
      }
    }
  }
}

/**
 * The sizes a lazy list's items had when last laid out, cached per item key, so scroll-linked
 * state (STATE_SEMANTICS.md §13) counts the rows above the viewport at their measured sizes
 * instead of a mean of whichever rows are visible (which made the offset jitter mid-list with
 * mixed row heights). Rows never laid out count at the mean measured size.
 */
internal class LazyListOffsetEstimator {
  private val sizeByKey = HashMap<Any, Int>()
  private val keyByIndex = HashMap<Int, Any>()
  private var itemCount = -1

  /** `(offset, extent)` in px (`core/src/scroll_primitives.rs::lazy_list_offset`). */
  fun sample(state: androidx.compose.foundation.lazy.LazyListState): Pair<Float, Float>? {
    val info = state.layoutInfo
    val items = info.visibleItemsInfo
    if (items.isEmpty()) return null
    if (info.totalItemsCount != itemCount) {
      // Inserts and removals shift indices; keys keep their sizes and re-attach when laid out.
      keyByIndex.clear()
      itemCount = info.totalItemsCount
    }
    for (item in items) {
      sizeByKey[item.key] = item.size
      keyByIndex[item.index] = item.key
    }
    val measured = HashMap<Int, Float>(keyByIndex.size)
    for ((index, key) in keyByIndex) sizeByKey[key]?.let { measured[index] = it.toFloat() }
    return ScrollPrimitives.lazyListOffset(
      measured,
      info.totalItemsCount,
      state.firstVisibleItemIndex,
      state.firstVisibleItemScrollOffset.toFloat(),
      info.mainAxisItemSpacing.toFloat(),
      info.beforeContentPadding.toFloat(),
      info.afterContentPadding.toFloat(),
      (info.viewportEndOffset - info.viewportStartOffset).toFloat(),
      state.canScrollBackward,
      state.canScrollForward,
    )
  }
}

/**
 * Writes a scroll view's scroll-linked state (STATE_SEMANTICS.md §13): `scroll_offset_key` and
 * `scroll_progress_key` from [sample] (`(offset, extent)` in px), when the view mounts and then at
 * most once per frame while the position changes (`snapshotFlow` emits once per applied snapshot),
 * never as an action. Values are dp, clamped to the extent, so overscroll is not reported.
 */
@Composable
internal fun ScrollLinkEffect(
  node: UpbNode,
  vp: Long,
  stateStore: StateStore,
  viewportState: AetherHostState,
  onStateChanged: (() -> Unit)?,
  sample: () -> Pair<Float, Float>?,
) {
  val offsetKey = node.scrollOffsetKey(vp).ifEmpty { null }
  val progressKey = node.scrollProgressKey(vp).ifEmpty { null }
  if (offsetKey == null && progressKey == null) return
  val density = androidx.compose.ui.platform.LocalDensity.current.density
  LaunchedEffect(offsetKey, progressKey, density) {
    var last: Pair<Float, Float>? = null
    androidx.compose.runtime.snapshotFlow { sample() }.collect { s ->
      if (s == null) return@collect
      val link = ScrollPrimitives.scrollLink(s.first / density, 0f, s.second / density)
      if (link == last) return@collect
      last = link
      val trusted = viewportState.isTrusted
      fun fmt(v: Float): String {
        val i = v.toInt()
        return if (v == i.toFloat()) i.toString() else v.toString()
      }
      stateStore.beginBatch()
      try {
        offsetKey?.let {
          stateStore.writeGatedState(it, fmt(link.first), StateWriteSource.LAYOUT_COMMAND, trusted)
        }
        progressKey?.let {
          stateStore.writeGatedState(it, fmt(link.second), StateWriteSource.LAYOUT_COMMAND, trusted)
        }
      } finally {
        stateStore.commitBatch()
      }
      onStateChanged?.invoke()
    }
  }
}

