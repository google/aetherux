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

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.MediumTopAppBar
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.material3.rememberTopAppBarState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * The collapsing header's math (STATE_SEMANTICS.md §13), mirroring `common/src/collapsing_header.rs`
 * and replayed against `conformance/testdata/collapsing_header_vectors.json`
 * (`AetherHostCommandTest`). Android draws the header with Material 3's own top app bars, whose
 * scroll behaviors implement the same rules; this object is the shared reference the tests pin and
 * the fraction rounding the renderer writes.
 */
internal object CollapsingHeaderMath {
  const val VARIANT_MEDIUM = 2
  const val VARIANT_SMALL = 3
  const val EXIT_UNTIL_COLLAPSED = 1
  const val ENTER_ALWAYS = 2
  const val PINNED = 3

  /** `(expanded, collapsed)` dp for [variant] in the Apple or Material family. */
  fun metrics(variant: Int, apple: Boolean): Pair<Float, Float> =
    if (apple) {
      if (variant == VARIANT_SMALL) 44f to 44f else 96f to 44f
    } else {
      when (variant) {
        VARIANT_MEDIUM -> 112f to 64f
        VARIANT_SMALL -> 64f to 64f
        else -> 152f to 64f
      }
    }

  fun minHeight(behavior: Int, expanded: Float, collapsed: Float): Float =
    when (behavior) {
      ENTER_ALWAYS -> if (collapsed < expanded) collapsed else 0f
      PINNED -> expanded
      else -> minOf(collapsed, expanded)
    }

  private fun finiteOr0(v: Float) = if (v.isFinite()) v else 0f

  fun height(
    behavior: Int,
    expanded: Float,
    collapsed: Float,
    offset: Float,
    previous: Float,
    delta: Float,
  ): Float {
    val off = finiteOr0(offset).coerceAtLeast(0f)
    val lo = minHeight(behavior, expanded, collapsed)
    return when (behavior) {
      PINNED -> expanded
      ENTER_ALWAYS -> {
        val prev = if (previous.isFinite()) previous else expanded
        val h = (prev - finiteOr0(delta)).coerceIn(lo, expanded)
        maxOf(h, expanded - off).coerceIn(lo, expanded)
      }
      else -> (expanded - off).coerceIn(lo, expanded)
    }
  }

  /** How far [height] has collapsed, in [0, 1] (4 decimals, half away from zero). */
  fun fraction(behavior: Int, expanded: Float, collapsed: Float, height: Float): Float {
    val range = expanded - minHeight(behavior, expanded, collapsed)
    if (range <= 0f || !height.isFinite()) return 0f
    return round4(((expanded - height) / range).coerceIn(0f, 1f))
  }

  fun round4(f: Float): Float = Math.round(f * 10_000.0).toFloat() / 10_000f

  fun snapHeight(behavior: Int, expanded: Float, collapsed: Float, height: Float): Float? {
    val lo = minHeight(behavior, expanded, collapsed)
    if (expanded - lo <= 0f || !height.isFinite() || height >= expanded || height <= lo) {
      return null
    }
    return if (fraction(behavior, expanded, collapsed, height) < 0.5f) expanded else lo
  }

  fun snapOffset(behavior: Int, expanded: Float, collapsed: Float, offset: Float): Float? {
    if (behavior == ENTER_ALWAYS || behavior == PINNED) return null
    val h = height(behavior, expanded, collapsed, offset, expanded, 0f)
    return snapHeight(behavior, expanded, collapsed, h)?.let { expanded - it }
  }

  sealed class FractionRequest {
    data class ScrollTo(val offset: Float) : FractionRequest()

    data class Height(val height: Float) : FractionRequest()
  }

  fun fractionRequest(
    behavior: Int,
    expanded: Float,
    collapsed: Float,
    offset: Float,
    extent: Float,
    height: Float,
    requested: Float,
  ): FractionRequest? {
    if (!(requested == 0f || requested == 1f) || behavior == PINNED) return null
    val lo = minHeight(behavior, expanded, collapsed)
    if (expanded - lo <= 0f || fraction(behavior, expanded, collapsed, height) == requested) {
      return null
    }
    val off = finiteOr0(offset).coerceAtLeast(0f)
    if (behavior == ENTER_ALWAYS) {
      val target = if (requested == 0f) expanded else maxOf(lo, expanded - off)
      return if (target != height) FractionRequest.Height(target) else null
    }
    if (requested == 0f) return FractionRequest.ScrollTo(0f)
    val target = minOf(expanded - collapsed, finiteOr0(extent).coerceAtLeast(0f))
    return if (target > off) FractionRequest.ScrollTo(target) else null
  }
}

/**
 * Whether [node] is a collapsing header's container: it has the config, and its first child (the
 * header) is followed by a vertical scroll view. Anything else renders as a plain box. The core
 * sets `RENDER_FLAG_HAS_SEMANTICS_EXTRAS` on every node with the config, so [renderFlags] without
 * it answers without a JNI call.
 */
internal fun isCollapsingHeaderContainer(node: UpbNode, vp: Long, renderFlags: Long): Boolean {
  if ((renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) == 0L) return false
  if (!node.hasCollapsingHeader(vp) || node.childCount(vp) < 2) return false
  val scroll = node.child(vp, 1)
  return scroll.isValid &&
    scroll.nodeTypeVal(vp) == ClientNodeType.SCROLL_VIEW &&
    (scroll.directionStr(vp) ?: "vertical") != "horizontal"
}

/**
 * A collapsing header (STATE_SEMANTICS.md §13) as Material 3 draws it: `LargeTopAppBar` /
 * `MediumTopAppBar` / `TopAppBar` over a column whose `nestedScroll` connects the bar's scroll
 * behavior (exit-until-collapsed, enter-always or pinned) to the scroll view below. The bar's
 * title is the header's first child (or the header itself when it is a TEXT) in the bar's own
 * typography, and its other children are the actions. The collapsed fraction reaches the state key
 * at most once per frame through `snapshotFlow`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RenderCollapsingHeaderContainer(
  node: UpbNode,
  vp: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
) {
  val variant = node.collapsingHeaderVariant(vp)
  val behaviorCode =
    node.collapsingHeaderBehavior(vp).let {
      if (it == 0) CollapsingHeaderMath.EXIT_UNTIL_COLLAPSED else it
    }
  val snaps = !node.hasCollapsingHeaderSnap(vp) || node.collapsingHeaderSnap(vp)
  val key = node.collapsingHeaderCollapsedFractionKey(vp).ifEmpty { null }
  val reducedMotion = rememberSystemReducedMotion()
  val snapSpec =
    when {
      !snaps -> null
      reducedMotion -> snap<Float>()
      else -> spring<Float>(stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow)
    }
  val barState = rememberTopAppBarState()
  // A small bar has nothing to collapse under exit-until-collapsed (its single row stays), which
  // Material 3's pinned behavior is; its exit behavior would scroll the row away.
  val small = variant == CollapsingHeaderMath.VARIANT_SMALL
  val behavior: TopAppBarScrollBehavior =
    when {
      behaviorCode == CollapsingHeaderMath.ENTER_ALWAYS ->
        TopAppBarDefaults.enterAlwaysScrollBehavior(barState, snapAnimationSpec = snapSpec)
      behaviorCode == CollapsingHeaderMath.PINNED || small ->
        TopAppBarDefaults.pinnedScrollBehavior(barState)
      else ->
        TopAppBarDefaults.exitUntilCollapsedScrollBehavior(barState, snapAnimationSpec = snapSpec)
    }
  if (key != null) {
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val scope = rememberCoroutineScope()
    val lastWritten = remember(key) { arrayOfNulls<Float>(1) }
    LaunchedEffect(key, behavior) {
      snapshotFlow { CollapsingHeaderMath.round4(behavior.state.collapsedFraction.coerceIn(0f, 1f)) }
        .collect { f ->
          if (f == lastWritten[0]) return@collect
          lastWritten[0] = f
          val text = if (f == f.toInt().toFloat()) f.toInt().toString() else f.toString()
          stateStore.writeGatedState(
            key,
            text,
            StateWriteSource.LAYOUT_COMMAND,
            viewportState.isTrusted,
          )
          onStateChanged?.invoke()
        }
    }
    DisposableEffect(key, stateStore, behavior, behaviorCode, small, reducedMotion) {
      var animJob: Job? = null
      val listener =
        object : StateStore.StateChangeListener {
          override fun onStateChanged(changedKey: String, value: String) {
            if (changedKey != key) return
            val requested = value.toFloatOrNull() ?: return
            if (!(requested == 0f || requested == 1f)) return
            if (requested == lastWritten[0]) return
            if (behaviorCode == CollapsingHeaderMath.PINNED) return
            if (small && behaviorCode != CollapsingHeaderMath.ENTER_ALWAYS) return
            animJob?.cancel()
            animJob =
              scope.launch {
                val limit = behavior.state.heightOffsetLimit
                if (limit >= 0f) return@launch
                val target = if (requested == 0f) 0f else limit
                if (behavior.state.heightOffset == target) return@launch
                val animSpec =
                  if (reducedMotion) {
                    snap<Float>()
                  } else {
                    spring<Float>(
                      stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow
                    )
                  }
                animate(
                  initialValue = behavior.state.heightOffset,
                  targetValue = target,
                  animationSpec = animSpec,
                ) { v, _ ->
                  behavior.state.heightOffset = v
                }
              }
          }
        }
      stateStore.registerListener(listener)
      onDispose {
        animJob?.cancel()
        stateStore.removeListener(listener)
      }
    }
  }

  val header = node.child(vp, 0)
  val scroll = node.child(vp, 1)
  val headerChildren = header.childCount(vp)
  val hasLeading = node.collapsingHeaderLeading(vp) && headerChildren >= 2
  val titleIndex = if (hasLeading) 1 else 0
  val actionsStart = if (hasLeading) 2 else 1
  val titleNode = if (headerChildren == 0) header else header.child(vp, titleIndex)
  val navigationIcon: @Composable () -> Unit = {
    if (hasLeading) {
      RenderComposeNodeSingleLean(
        node = header.child(vp, 0),
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        parentHandle = header.handle,
        navigationListener = navigationListener,
        env = env,
      )
    }
  }
  val title: @Composable () -> Unit = {
    if (titleNode.nodeTypeVal(vp) == ClientNodeType.TEXT) {
      rememberNodeVersion(viewportState, titleNode).intValue
      Text(
        text = titleNode.textValueStr(vp) ?: "",
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.semantics { heading() },
      )
    } else {
      RenderComposeNodeSingleLean(
        node = titleNode,
        viewportState = viewportState,
        stateStore = stateStore,
        modifier = Modifier.semantics { heading() },
        layoutCache = layoutCache,
        parentHandle = header.handle,
        navigationListener = navigationListener,
        env = env,
      )
    }
  }
  val actions: @Composable RowScope.() -> Unit = {
    for (i in actionsStart until headerChildren) {
      RenderComposeNodeSingleLean(
        node = header.child(vp, i),
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        parentHandle = header.handle,
        navigationListener = navigationListener,
        env = env,
      )
    }
  }
  Column(layoutModifier.nestedScroll(behavior.nestedScrollConnection)) {
    when (variant) {
      CollapsingHeaderMath.VARIANT_SMALL ->
        TopAppBar(
          title = title,
          navigationIcon = navigationIcon,
          actions = actions,
          scrollBehavior = behavior,
        )
      CollapsingHeaderMath.VARIANT_MEDIUM ->
        MediumTopAppBar(
          title = title,
          navigationIcon = navigationIcon,
          actions = actions,
          scrollBehavior = behavior,
        )
      else ->
        LargeTopAppBar(
          title = title,
          navigationIcon = navigationIcon,
          actions = actions,
          scrollBehavior = behavior,
        )
    }
    RenderComposeNodeSingleLean(
      node = scroll,
      viewportState = viewportState,
      stateStore = stateStore,
      modifier = Modifier.weight(1f).fillMaxWidth(),
      layoutCache = layoutCache,
      parentHandle = node.handle,
      navigationListener = navigationListener,
      env = env,
    )
  }
}
