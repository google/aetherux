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
@file:OptIn(
  androidx.compose.ui.ExperimentalComposeUiApi::class,
  androidx.compose.animation.ExperimentalSharedTransitionApi::class,
)

package com.google.aetherux.render

import android.content.Context
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.IntState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.CoroutineScope

internal const val UNKNOWN_RENDER_FLAGS = -1L
internal const val UNKNOWN_NODE_TYPE_CODE = -1

@androidx.compose.runtime.Stable
internal class LeanRenderEnv(
  var vp: Long,
  var viewportState: AetherHostState,
  var layoutVersion: Int,
  var stateStore: StateStore,
  var layoutCache: LayoutCache?,
  var navigationListener: NavigationListener?,
  var rootHandle: Long,
  var rootParentHandle: Long,
  var recompositionProbe: ((UpbNode) -> Unit)?,
  var parentInert: Boolean,
  var interactionTextColor: InteractionTextColor?,
  var useDefaultPlainStaticText: Boolean,
  var scrollViewportId: String,
  var hasScrollContainer: Boolean,
  var hasCustomComponentOverrides: Boolean,
  var colorScheme: ColorScheme,
  var coroutineScope: CoroutineScope,
  var activeNamespace: String,
  var activePath: String,
  var androidContext: Context,
  var engine: AotEngine?,
  var onStateChanged: (() -> Unit)?,
  var prefetchCoordinator: PrefetchCoordinator,
  var layoutDirection: androidx.compose.ui.unit.LayoutDirection,
  var sharedTransitionScope: SharedTransitionScope?,
  var animatedVisibilityScope: AnimatedVisibilityScope?,
  var aetherLocaleList: androidx.compose.ui.text.intl.LocaleList?,
  var aetherTextDirection: androidx.compose.ui.text.style.TextDirection?,
  var plainStaticTextStyle: androidx.compose.ui.text.TextStyle,
  var inheritedTextAlignCode: Int = 0,
  var paintEpoch: Int = 0,
) {
  var pendingNodeHandle: Long = INVALID_NODE_HANDLE
  var pendingRenderFlags: Long = UNKNOWN_RENDER_FLAGS
  var pendingParentHandle: Long = INVALID_NODE_HANDLE
  var pendingParentFlags: Long = UNKNOWN_RENDER_FLAGS
  private var sharedComponentContext: ComposeComponentContext? = null

  @Composable
  fun invokeCustomBuilder(
    builder: ComposeComponentBuilder,
    node: UpbNode,
    layoutModifier: Modifier,
    parentHandle: Long,
    contentPaddingModifier: Modifier = Modifier,
  ) {
    if (contentPaddingModifier === Modifier) {
      val ctx =
        sharedComponentContext
          ?: ComposeComponentContext(
              viewportState = viewportState,
              stateStore = stateStore,
              scope = coroutineScope,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
            )
            .also {
              it.leanEnv = this
              sharedComponentContext = it
            }
      val prevParentHandle = ctx.parentHandle
      ctx.parentHandle = parentHandle
      builder(node, layoutModifier, ctx)
      ctx.parentHandle = prevParentHandle
    } else {
      val parent =
        if (parentHandle != INVALID_NODE_HANDLE && parentHandle != 0L) UpbNode(parentHandle)
        else null
      val ctx =
        ComposeComponentContext(
          viewportState = viewportState,
          stateStore = stateStore,
          scope = coroutineScope,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          parent = parent,
          contentPaddingModifier = contentPaddingModifier,
        )
      ctx.leanEnv = this
      ctx.parentHandle = parentHandle
      builder(node, layoutModifier, ctx)
    }
  }
}

private class LeanRenderEnvHolder(var env: LeanRenderEnv)

@Composable
internal fun rememberLeanRenderEnv(
  vp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  rootHandle: Long,
  rootParentHandle: Long,
): LeanRenderEnv {
  val layoutVersion = viewportState.layoutVersion.intValue
  val paintEpoch = viewportState.paintEpochState.intValue
  val probe = LocalRecompositionProbe.current
  val parentInert = LocalInert.current
  val interactionTextColor = LocalInteractionTextColor.current
  val baseStyle = LocalTextStyle.current
  val contentColor = androidx.compose.material3.LocalContentColor.current
  val useDefaultPlainStaticText =
    isDefaultAmbientTextStyle(baseStyle, contentColor) || PerfFlags.androidNativeTextParity
  val scrollViewportId = ScrollRegistry.idFor(viewportState)
  val hasScrollContainer =
    scrollViewportId.isNotEmpty() && ScrollRegistry.hasScrollContainer(scrollViewportId)
  val runtimeOverrides = viewportState.runtimeScope.componentOverrides
  // The legacy `CustomComponentRegistry` renders CUSTOM nodes only, so it never needs the
  // built-in fast paths turned off.
  val hasCustomComponentOverrides =
    ComponentRegistry.hasAnyBuiltInOverride() ||
      (runtimeOverrides.isNotEmpty() &&
        runtimeOverrides.keys.any { ComponentRegistry.isBuiltInFastPathType(it) })
  val colorScheme = Theme.colorScheme
  val coroutineScope = LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val activeNamespace = LocalActiveNamespace.current
  val activePath = LocalActivePath.current
  val androidContext = LocalContext.current
  val engine = LocalEngine.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val prefetchCoordinator = LocalPrefetchCoordinator.current
  val layoutDirection = LocalLayoutDirection.current
  val sharedTransitionScope = LocalSharedTransitionScope.current
  val animatedVisibilityScope = LocalAnimatedVisibilityScope.current
  val aetherLocaleList = LocalAetherLocaleList.current
  val aetherTextDirection = LocalAetherTextDirection.current
  val nativeTextParity = PerfFlags.androidNativeTextParity
  val plainStaticTextStyle =
    remember(aetherLocaleList, aetherTextDirection, nativeTextParity) {
      val basePlain = effectivePlainStaticTextStyle()
      if (aetherLocaleList != null || aetherTextDirection != null) {
        basePlain.copy(
          localeList = aetherLocaleList,
          textDirection =
            aetherTextDirection ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
        )
      } else {
        basePlain
      }
    }
  val holder = remember {
    LeanRenderEnvHolder(
      LeanRenderEnv(
        vp = vp,
        viewportState = viewportState,
        layoutVersion = layoutVersion,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        rootHandle = rootHandle,
        rootParentHandle = rootParentHandle,
        recompositionProbe = probe,
        parentInert = parentInert,
        interactionTextColor = interactionTextColor,
        useDefaultPlainStaticText = useDefaultPlainStaticText,
        scrollViewportId = scrollViewportId,
        hasScrollContainer = hasScrollContainer,
        hasCustomComponentOverrides = hasCustomComponentOverrides,
        colorScheme = colorScheme,
        coroutineScope = coroutineScope,
        activeNamespace = activeNamespace,
        activePath = activePath,
        androidContext = androidContext,
        engine = engine,
        onStateChanged = onStateChanged,
        prefetchCoordinator = prefetchCoordinator,
        layoutDirection = layoutDirection,
        sharedTransitionScope = sharedTransitionScope,
        animatedVisibilityScope = animatedVisibilityScope,
        aetherLocaleList = aetherLocaleList,
        aetherTextDirection = aetherTextDirection,
        plainStaticTextStyle = plainStaticTextStyle,
        paintEpoch = paintEpoch,
      )
    )
  }
  val prev = holder.env
  if (
    prev.vp != vp ||
      prev.viewportState !== viewportState ||
      prev.layoutVersion != layoutVersion ||
      prev.paintEpoch != paintEpoch ||
      prev.stateStore !== stateStore ||
      prev.parentInert != parentInert ||
      prev.interactionTextColor != interactionTextColor ||
      prev.useDefaultPlainStaticText != useDefaultPlainStaticText ||
      prev.hasCustomComponentOverrides != hasCustomComponentOverrides ||
      prev.colorScheme != colorScheme ||
      prev.layoutDirection != layoutDirection ||
      prev.activeNamespace != activeNamespace ||
      prev.activePath != activePath ||
      prev.sharedTransitionScope !== sharedTransitionScope ||
      prev.animatedVisibilityScope !== animatedVisibilityScope ||
      prev.aetherLocaleList != aetherLocaleList ||
      prev.aetherTextDirection != aetherTextDirection
  ) {
    val updated =
      LeanRenderEnv(
        vp = vp,
        viewportState = viewportState,
        layoutVersion = layoutVersion,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        rootHandle = rootHandle,
        rootParentHandle = rootParentHandle,
        recompositionProbe = probe,
        parentInert = parentInert,
        interactionTextColor = interactionTextColor,
        useDefaultPlainStaticText = useDefaultPlainStaticText,
        scrollViewportId = scrollViewportId,
        hasScrollContainer = hasScrollContainer,
        hasCustomComponentOverrides = hasCustomComponentOverrides,
        colorScheme = colorScheme,
        coroutineScope = coroutineScope,
        activeNamespace = activeNamespace,
        activePath = activePath,
        androidContext = androidContext,
        engine = engine,
        onStateChanged = onStateChanged,
        prefetchCoordinator = prefetchCoordinator,
        layoutDirection = layoutDirection,
        sharedTransitionScope = sharedTransitionScope,
        animatedVisibilityScope = animatedVisibilityScope,
        aetherLocaleList = aetherLocaleList,
        aetherTextDirection = aetherTextDirection,
        plainStaticTextStyle = plainStaticTextStyle,
        paintEpoch = paintEpoch,
      )
    holder.env = updated
    return updated
  }
  prev.layoutCache = layoutCache
  prev.navigationListener = navigationListener
  prev.rootHandle = rootHandle
  prev.rootParentHandle = rootParentHandle
  prev.recompositionProbe = probe
  prev.scrollViewportId = scrollViewportId
  prev.hasScrollContainer = hasScrollContainer
  prev.coroutineScope = coroutineScope
  prev.androidContext = androidContext
  prev.engine = engine
  prev.onStateChanged = onStateChanged
  prev.prefetchCoordinator = prefetchCoordinator
  prev.plainStaticTextStyle = plainStaticTextStyle
  return prev
}

internal fun resolveLeanParentHandle(
  node: UpbNode,
  knownParentHandle: Long,
  env: LeanRenderEnv,
): Long {
  if (knownParentHandle != INVALID_NODE_HANDLE) return knownParentHandle
  val handle = node.handle
  if (handle == env.rootHandle) return env.rootParentHandle
  return UpbTreeBridge.nativeTreeParent(env.vp, handle)
}

@Composable
@Suppress("NOTHING_TO_INLINE")
internal inline fun RenderChildNodeLean(
  child: UpbNode,
  childModifier: Modifier,
  env: LeanRenderEnv,
  childFlags: Long,
  parentHandle: Long,
  parentFlags: Long,
) {
  env.pendingNodeHandle = child.handle
  env.pendingRenderFlags = childFlags
  env.pendingParentHandle = parentHandle
  env.pendingParentFlags = parentFlags
  RenderComposeNodeLean(node = child, modifier = childModifier, env = env)
  env.pendingNodeHandle = INVALID_NODE_HANDLE
}

internal class NodeVersionHolder(
  var handle: Long,
  var state: IntState,
  var parentHandle: Long = INVALID_NODE_HANDLE,
  var parentFlags: Long = UNKNOWN_RENDER_FLAGS,
)

/**
 * The last modifier [buildLeanVisualModifier] built for one composed node, plus every input it was
 * built from. A recomposition with all inputs equal reuses it instead of re-reading the node's box
 * style over JNI and reallocating the modifier chain.
 *
 * The node's data is covered by [AetherHostState.nodeEditStamp] of the node and of its parent (a
 * structural edit to the parent can move the node, e.g. its `listitem` index) plus
 * [AetherHostState.layoutVersion] for a new generation; the rest of the builder's inputs are the
 * fields below.
 */
internal class LeanModifierMemo {
  var handle = INVALID_NODE_HANDLE
  var styleVp = 0L
  var renderFlags = 0L
  var rawParentHandle = INVALID_NODE_HANDLE
  var nodeVersion = 0
  var editStamp = 0
  var parentEditStamp = 0
  var layoutVersion = 0
  var paintEpoch = 0
  var baseModifier: Modifier? = null
  var viewportState: AetherHostState? = null
  var colorScheme: ColorScheme? = null
  var layoutDirection: androidx.compose.ui.unit.LayoutDirection? = null
  var result: Modifier? = null

  inline fun getOrBuild(
    handle: Long,
    styleVp: Long,
    renderFlags: Long,
    rawParentHandle: Long,
    nodeVersion: Int,
    env: LeanRenderEnv,
    baseModifier: Modifier,
    build: () -> Modifier,
  ): Modifier {
    val viewportState = env.viewportState
    val editStamp = viewportState.nodeEditStamp(handle)
    val parentEditStamp = viewportState.nodeEditStamp(rawParentHandle)
    val cached = result
    if (
      cached != null &&
        this.handle == handle &&
        this.styleVp == styleVp &&
        this.renderFlags == renderFlags &&
        this.rawParentHandle == rawParentHandle &&
        this.nodeVersion == nodeVersion &&
        this.editStamp == editStamp &&
        this.parentEditStamp == parentEditStamp &&
        this.layoutVersion == env.layoutVersion &&
        this.paintEpoch == env.paintEpoch &&
        this.viewportState === viewportState &&
        this.colorScheme == env.colorScheme &&
        this.layoutDirection == env.layoutDirection &&
        this.baseModifier == baseModifier
    ) {
      return cached
    }
    val built = build()
    this.handle = handle
    this.styleVp = styleVp
    this.renderFlags = renderFlags
    this.rawParentHandle = rawParentHandle
    this.nodeVersion = nodeVersion
    this.editStamp = editStamp
    this.parentEditStamp = parentEditStamp
    this.layoutVersion = env.layoutVersion
    this.paintEpoch = env.paintEpoch
    this.viewportState = viewportState
    this.colorScheme = env.colorScheme
    this.layoutDirection = env.layoutDirection
    this.baseModifier = baseModifier
    result = built
    return built
  }
}

/**
 * The version state of [node], remembered per handle.
 *
 * Callers read `intValue` in their own recompose scope; that read is the subscription
 * [AetherHostState.applyDataUpdate] invalidates when the native side reports this node as changed.
 */
@Composable
internal inline fun rememberNodeVersion(viewportState: AetherHostState, node: UpbNode): IntState {
  if (PerfFlags.optimizedUpdates) {
    val handle = node.handle
    val holder = remember { NodeVersionHolder(handle, viewportState.versionOf(handle)) }
    if (holder.handle != handle) {
      holder.handle = handle
      holder.state = viewportState.versionOf(handle)
    }
    return holder.state
  }
  return remember(node.handle) { viewportState.versionOf(node.handle) }
}
