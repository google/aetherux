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

import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.NavigationListener

@Composable
fun RenderComposeNode(
  nodeId: String,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parent: UpbNode? = null,
  navigationListener: NavigationListener? = null,
) {
  val localVp = LocalViewportHandle.current
  val rawVp = viewportState.getRawHandleOrZero()
  val vp = if (localVp != 0L) localVp else rawVp
  val layoutVer = if (localVp != 0L && localVp != rawVp) 0 else viewportState.layoutVersion.intValue
  val resolvedNode = remember(nodeId, layoutVer, vp) { upbFindById(vp, nodeId) }
  if (!resolvedNode.isValid) return
  RenderComposeNode(
    node = resolvedNode,
    viewportState = viewportState,
    stateStore = stateStore,
    modifier = modifier,
    layoutCache = layoutCache,
    parent = parent,
    navigationListener = navigationListener,
  )
}

// Stable parameter forward-compatible overload to protect custom components
@Composable
fun RenderComposeNode(
  node: UpbNode,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parent: UpbNode? = null,
  navigationListener: NavigationListener? = null,
) {
  if (!node.isValid) return
  val localVp = LocalViewportHandle.current
  val targetVp =
    if (localVp != 0L && LocalViewportState.current === viewportState) {
      localVp
    } else {
      node.resolveVp().let { if (it != 0L) it else viewportState.getRawHandleOrZero() }
    }
  if (parent == null) {
    WithFixedFrame(node, targetVp, viewportState, modifier) {
      RenderComposeNodeInViewport(
        node = node,
        targetVp = targetVp,
        viewportState = viewportState,
        stateStore = stateStore,
        modifier = it,
        layoutCache = layoutCache,
        parentHandle = INVALID_NODE_HANDLE,
        navigationListener = navigationListener,
      )
    }
  } else {
    RenderComposeNodeInViewport(
      node = node,
      targetVp = targetVp,
      viewportState = viewportState,
      stateStore = stateStore,
      modifier = modifier,
      layoutCache = layoutCache,
      parentHandle = parent.handle,
      navigationListener = navigationListener,
    )
  }
}

@Composable
private fun RenderComposeNodeInViewport(
  node: UpbNode,
  targetVp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier,
  layoutCache: LayoutCache?,
  parentHandle: Long,
  navigationListener: NavigationListener?,
) {
  val lean = PerfFlags.leanComposeNode
  val existingViewportScope = LocalViewportCoroutineScope.current
  val rootViewportScope = existingViewportScope ?: rememberCoroutineScope()
  val needsViewportLocals =
    LocalViewportHandle.current != targetVp ||
      LocalViewportState.current !== viewportState ||
      existingViewportScope == null
  if (needsViewportLocals) {
    // The core seeded this viewport's suspenses whose sources this client loads; this viewport's
    // seeds no source claimed within the layout's first frames are dropped (STATE_SEMANTICS.md §27
    // rule 5). Another viewport's (a nested lazy view's) are its own to drop. A streamed layout's
    // later frame can seed again (rule 6), so it restarts the count.
    val layoutGeneration = viewportState.layoutVersion.intValue
    val seedEpoch = viewportState.suspenseSeedEpoch.intValue
    LaunchedEffect(viewportState, layoutGeneration, seedEpoch) {
      withFrameNanos {}
      withFrameNanos {}
      settleSuspenseSeeds(stateStore, viewportState.getRawHandleOrZero().toString())
    }
    CompositionLocalProvider(
      LocalViewportState provides viewportState,
      LocalViewportHandle provides targetVp,
      LocalViewportCoroutineScope provides rootViewportScope,
    ) {
      if (lean) {
        val env =
          rememberLeanRenderEnv(
            vp = targetVp,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            rootHandle = node.handle,
            rootParentHandle = parentHandle,
          )
        RenderComposeNodeLean(node = node, modifier = modifier, env = env)
      } else {
        RenderComposeNodeInternal(
          node = node,
          viewportState = viewportState,
          stateStore = stateStore,
          modifier = modifier,
          layoutCache = layoutCache,
          parentHandle = parentHandle,
          navigationListener = navigationListener,
        )
      }
    }
  } else {
    if (lean) {
      val env =
        rememberLeanRenderEnv(
          vp = targetVp,
          viewportState = viewportState,
          stateStore = stateStore,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          rootHandle = node.handle,
          rootParentHandle = parentHandle,
        )
      RenderComposeNodeLean(node = node, modifier = modifier, env = env)
    } else {
      RenderComposeNodeInternal(
        node = node,
        viewportState = viewportState,
        stateStore = stateStore,
        modifier = modifier,
        layoutCache = layoutCache,
        parentHandle = parentHandle,
        navigationListener = navigationListener,
      )
    }
  }
}

@Composable
@NonRestartableComposable
fun RenderComposeNodeSingle(
  node: UpbNode,
  context: ComposeComponentContext,
  modifier: Modifier = Modifier,
  parent: UpbNode? = null,
) {
  if (!node.isValid) return
  val parentHandle = parent?.handle ?: context.parentHandle
  RenderComposeNodeSingleLean(
    node = node,
    viewportState = context.viewportState,
    stateStore = context.stateStore,
    modifier = modifier,
    layoutCache = context.layoutCache,
    parentHandle = parentHandle,
    navigationListener = context.navigationListener,
    env = context.leanEnv,
  )
}

@Composable
@NonRestartableComposable
fun RenderComposeNodeSingle(
  node: UpbNode,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parent: UpbNode? = null,
  navigationListener: NavigationListener? = null,
) {
  if (!node.isValid) return
  val parentHandle = parent?.handle ?: INVALID_NODE_HANDLE
  if (PerfFlags.leanComposeNode) {
    val env =
      rememberLeanRenderEnv(
        vp = LocalViewportHandle.current,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        rootHandle = node.handle,
        rootParentHandle = parentHandle,
      )
    RenderChildNodeLean(
      child = node,
      childModifier = modifier,
      env = env,
      childFlags = UNKNOWN_RENDER_FLAGS,
      parentHandle = parentHandle,
      parentFlags = UNKNOWN_RENDER_FLAGS,
    )
  } else {
    RenderComposeNodeInternal(
      node = node,
      viewportState = viewportState,
      stateStore = stateStore,
      modifier = modifier,
      layoutCache = layoutCache,
      parentHandle = parentHandle,
      navigationListener = navigationListener,
    )
  }
}

@Composable
@NonRestartableComposable
internal fun RenderComposeNodeSingleLean(
  node: UpbNode,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parentHandle: Long,
  parentFlags: Long = UNKNOWN_RENDER_FLAGS,
  nodeRenderFlags: Long = UNKNOWN_RENDER_FLAGS,
  nodeTypeCode: Int = UNKNOWN_NODE_TYPE_CODE,
  navigationListener: NavigationListener? = null,
  env: LeanRenderEnv? = null,
) {
  if (!node.isValid) return
  if (PerfFlags.leanComposeNode) {
    val resolvedEnv =
      env
        ?: rememberLeanRenderEnv(
          vp = LocalViewportHandle.current,
          viewportState = viewportState,
          stateStore = stateStore,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          rootHandle = node.handle,
          rootParentHandle = parentHandle,
        )
    RenderChildNodeLean(
      child = node,
      childModifier = modifier,
      env = resolvedEnv,
      childFlags = nodeRenderFlags,
      parentHandle = parentHandle,
      parentFlags = parentFlags,
    )
  } else {
    RenderComposeNodeSingle(
      node = node,
      viewportState = viewportState,
      stateStore = stateStore,
      modifier = modifier,
      layoutCache = layoutCache,
      parent =
        if (parentHandle != INVALID_NODE_HANDLE && parentHandle != 0L) UpbNode(parentHandle)
        else null,
      navigationListener = navigationListener,
    )
  }
}

@Composable
internal fun RenderComposeNodeLean(node: UpbNode, modifier: Modifier, env: LeanRenderEnv) {
  if (!node.isValid) return
  val styleVp = env.vp
  val viewportState = env.viewportState
  val hasPending = env.pendingNodeHandle == node.handle
  var renderFlags =
    if (hasPending && env.pendingRenderFlags != UNKNOWN_RENDER_FLAGS) {
      env.pendingRenderFlags
    } else {
      node.renderFlags(styleVp)
    }
  var rawParentHandle = if (hasPending) env.pendingParentHandle else INVALID_NODE_HANDLE
  var parentFlags = if (hasPending) env.pendingParentFlags else UNKNOWN_RENDER_FLAGS
  env.pendingNodeHandle = INVALID_NODE_HANDLE

  val optimized = PerfFlags.optimizedUpdates
  val nodeVersion =
    if ((renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
      if (optimized) {
        val handle = node.handle
        val holder = remember {
          NodeVersionHolder(
            handle = handle,
            state = viewportState.versionOf(handle),
            parentHandle = rawParentHandle,
            parentFlags = parentFlags,
          )
        }
        if (holder.handle != handle) {
          holder.handle = handle
          holder.state = viewportState.versionOf(handle)
          holder.parentHandle = rawParentHandle
          holder.parentFlags = parentFlags
        } else if (hasPending) {
          if (rawParentHandle != INVALID_NODE_HANDLE) holder.parentHandle = rawParentHandle
          if (parentFlags != UNKNOWN_RENDER_FLAGS) holder.parentFlags = parentFlags
        } else {
          if (rawParentHandle == INVALID_NODE_HANDLE) rawParentHandle = holder.parentHandle
          if (parentFlags == UNKNOWN_RENDER_FLAGS) parentFlags = holder.parentFlags
        }
        holder.state.intValue
      } else {
        rememberNodeVersion(viewportState, node).intValue
      }
    } else {
      0
    }
  if (nodeVersion > 0 && hasPending && env.pendingRenderFlags != UNKNOWN_RENDER_FLAGS) {
    renderFlags = node.renderFlags(styleVp)
  }
  val canUnmount =
    (renderFlags and RENDER_FLAG_HAS_ANIMATION) != 0L && node.hasUnmountTransition(styleVp)
  val unmountRetention = if (canUnmount) remember(node.handle) { UnmountRetentionState() } else null
  val isHidden =
    (renderFlags and RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY) != 0L && node.hiddenVal(styleVp)
  var isExiting = false
  var onUnmountFinished: (() -> Unit)? = null
  if (isHidden) {
    if (
      unmountRetention == null ||
        !unmountRetention.wasVisible ||
        unmountRetention.settledWhileHidden.value
    ) {
      return
    }
    isExiting = true
    onUnmountFinished = {
      unmountRetention.wasVisible = false
      unmountRetention.settledWhileHidden.value = true
    }
  } else if (unmountRetention != null) {
    unmountRetention.wasVisible = true
    if (unmountRetention.settledWhileHidden.value) {
      unmountRetention.settledWhileHidden.value = false
    }
  }
  // HTML `popover`: hidden until a `popovertarget` opens it, then drawn above the page
  // (FormExtras.kt). Only an authored id can be targeted, and an authored id sets
  // `MAY_BE_INVALIDATED`, so every other node skips the read.
  if ((renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
    val popoverMode = popoverModeOf(node.popoverMode(styleVp))
    if (popoverMode != null && LocalPopoverContentHandle.current != node.handle) {
      RenderPopoverNode(
        node = node,
        vp = styleVp,
        mode = popoverMode,
        renderFlags = renderFlags,
        stateStore = env.stateStore,
        onStateChanged = env.onStateChanged,
      ) {
        RenderComposeNodeLean(node, Modifier, env)
      }
      return
    }
  }
  env.recompositionProbe?.let { probe -> SideEffect { probe(node) } }

  val complexMask =
    if (optimized) {
      RENDER_FLAG_LEAN_COMPLEX_DECORATION_MASK and RENDER_FLAG_HAS_A11Y_PROPS.inv()
    } else {
      RENDER_FLAG_LEAN_COMPLEX_DECORATION_MASK
    }
  if ((renderFlags and complexMask) == 0L && !env.parentInert) {
    val decorationBits = renderFlags and RENDER_FLAG_LEAN_DECORATION_MASK
    val nodeType = renderFlagsNodeType(renderFlags, node, styleVp)
    val isFullWidthOnlyDecoration =
      decorationBits == RENDER_FLAG_HAS_SIZE_CONSTRAINTS &&
        (renderFlags and
          (RENDER_FLAG_IS_FULL_WIDTH or
            RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
            RENDER_FLAG_HAS_MIN_MAX_WIDTH or
            RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) == RENDER_FLAG_IS_FULL_WIDTH
    val sizedModifier =
      when {
        decorationBits == 0L -> modifier
        isFullWidthOnlyDecoration -> modifier.fillMaxWidth()
        else -> {
          val memo = remember { LeanModifierMemo() }
          memo.getOrBuild(
            handle = node.handle,
            styleVp = styleVp,
            renderFlags = renderFlags,
            rawParentHandle = rawParentHandle,
            nodeVersion = nodeVersion,
            env = env,
            baseModifier = modifier,
          ) {
            buildLeanVisualModifier(
              node = node,
              styleVp = styleVp,
              renderFlags = renderFlags,
              baseModifier = modifier,
              nodeType = nodeType,
              rawParentHandle = rawParentHandle,
              env = env,
            )
          }
        }
      }
    val contentPaddingModifier =
      if (
        (decorationBits and RENDER_FLAG_STYLE_PADDING) != 0L &&
          (nodeType == ClientNodeType.SCROLL_VIEW ||
            node.isScrollableStack(styleVp, renderFlags, nodeType, lean = true))
      ) {
        Modifier.resolvePaddingModifier(node, styleVp, viewportState, renderFlags, isMargin = false)
      } else {
        Modifier
      }
    val probeBounds = LayoutBoundsProbe.enabled
    val finalLayoutModifier =
      if (
        env.hasScrollContainer &&
          (probeBounds || (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L)
      ) {
        val id = node.id(styleVp)
        if (id.isNotEmpty() && (probeBounds || !isCompilerAutoId(id))) {
          val viewportId = env.scrollViewportId
          sizedModifier.onPlaced { coordinates ->
            ScrollRegistry.registerLayoutCoordinates(viewportId, id, coordinates)
          }
        } else {
          sizedModifier
        }
      } else {
        sizedModifier
      }
    if (
      (renderFlags and RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0L && !env.hasCustomComponentOverrides
    ) {
      RenderPlainStaticTextNode(
        node = node,
        vp = styleVp,
        modifier = finalLayoutModifier,
        env = env,
        mayBeInvalidated = (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L,
      )
      return
    }
    if (!env.hasCustomComponentOverrides) {
      when (nodeType) {
        ClientNodeType.TEXT -> {
          RenderTextNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            env = env,
          )
          return
        }
        ClientNodeType.BOX -> {
          val parentHandle = resolveLeanParentHandle(node, rawParentHandle, env)
          RenderBoxNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            parentHandle = parentHandle,
            parentFlags = parentFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = env.stateStore,
            layoutCache = env.layoutCache,
            navigationListener = env.navigationListener,
            env = env,
          )
          return
        }
        ClientNodeType.STACK,
        ClientNodeType.EACH -> {
          val parentHandle = resolveLeanParentHandle(node, rawParentHandle, env)
          RenderStackNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            parentHandle = parentHandle,
            parentFlags = parentFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = env.stateStore,
            layoutCache = env.layoutCache,
            navigationListener = env.navigationListener,
            env = env,
            contentPaddingModifier = contentPaddingModifier,
          )
          return
        }
        ClientNodeType.BUTTON -> {
          ComponentRegistry.RenderButtonNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = env.stateStore,
            layoutCache = env.layoutCache,
            navigationListener = env.navigationListener,
            env = env,
          )
          return
        }
        ClientNodeType.IMAGE -> {
          ComponentRegistry.RenderImageNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            layoutCache = env.layoutCache,
            env = env,
            stateStore = env.stateStore,
          )
          return
        }
        ClientNodeType.SCROLL_VIEW -> {
          ComponentRegistry.RenderScrollViewNode(
            node = node,
            vp = styleVp,
            layoutModifier = finalLayoutModifier,
            contentPaddingModifier = contentPaddingModifier,
            viewportState = viewportState,
            stateStore = env.stateStore,
            layoutCache = env.layoutCache,
            navigationListener = env.navigationListener,
            env = env,
          )
          return
        }
        else -> {}
      }
    }
    if (nodeType == ClientNodeType.CUSTOM) {
      val builder = customComponentBuilder(node.customTypeStr(styleVp) ?: "", viewportState)
      if (builder != null) {
        val parentHandle = resolveLeanParentHandle(node, rawParentHandle, env)
        env.invokeCustomBuilder(
          builder = builder,
          node = node,
          layoutModifier = finalLayoutModifier,
          parentHandle = parentHandle,
          contentPaddingModifier = contentPaddingModifier,
        )
        return
      }
    }
    val parentHandle = resolveLeanParentHandle(node, rawParentHandle, env)
    RenderNodeComponentBody(
      node = node,
      styleVp = styleVp,
      renderFlags = renderFlags,
      nodeType = nodeType,
      nodeId = null,
      typeKey = null,
      finalLayoutModifier = finalLayoutModifier,
      contentPaddingModifier = contentPaddingModifier,
      viewportState = viewportState,
      stateStore = env.stateStore,
      layoutCache = env.layoutCache,
      parentHandle = parentHandle,
      parentFlags = parentFlags,
      navigationListener = env.navigationListener,
      layoutDirection = null,
      needsInertProvider = false,
      interactionTextColor = null,
      env = env,
    )
    return
  }

  val parentHandle = resolveLeanParentHandle(node, rawParentHandle, env)
  RenderComposeNodeDecoratedLean(
    node = node,
    modifier = modifier,
    env = env,
    renderFlags = renderFlags,
    parentHandle = parentHandle,
    parentFlags = parentFlags,
    isExiting = isExiting,
    onUnmountFinished = onUnmountFinished,
  )
}

@Composable
@NonRestartableComposable
private fun RenderComposeNodeDecoratedLean(
  node: UpbNode,
  modifier: Modifier,
  env: LeanRenderEnv,
  renderFlags: Long,
  parentHandle: Long,
  parentFlags: Long,
  isExiting: Boolean = false,
  onUnmountFinished: (() -> Unit)? = null,
) {
  RenderComposeNodeDecoratedBody(
    node = node,
    styleVp = env.vp,
    viewportState = env.viewportState,
    stateStore = env.stateStore,
    modifier = modifier,
    layoutCache = env.layoutCache,
    parentHandle = parentHandle,
    parentFlags = parentFlags,
    renderFlags = renderFlags,
    nodeType = renderFlagsNodeType(renderFlags, node, env.vp),
    parentInert = env.parentInert,
    initialNodeId = null,
    navigationListener = env.navigationListener,
    env = env,
    isExiting = isExiting,
    onUnmountFinished = onUnmountFinished,
  )
}

@Composable
fun RenderComposeNodeInternal(
  node: UpbNode,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parent: UpbNode? = null,
  navigationListener: NavigationListener? = null,
) {
  RenderComposeNodeInternal(
    node = node,
    viewportState = viewportState,
    stateStore = stateStore,
    modifier = modifier,
    layoutCache = layoutCache,
    parentHandle = parent?.handle ?: INVALID_NODE_HANDLE,
    navigationListener = navigationListener,
  )
}

@Composable
internal fun RenderComposeNodeInternal(
  node: UpbNode,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  parentHandle: Long = INVALID_NODE_HANDLE,
  parentFlags: Long = UNKNOWN_RENDER_FLAGS,
  nodeRenderFlags: Long = UNKNOWN_RENDER_FLAGS,
  nodeTypeCode: Int = UNKNOWN_NODE_TYPE_CODE,
  navigationListener: NavigationListener? = null,
) {
  val styleVp = LocalViewportHandle.current
  val lean = PerfFlags.leanComposeNode
  var renderFlags =
    if (lean && nodeRenderFlags != UNKNOWN_RENDER_FLAGS) nodeRenderFlags
    else node.renderFlags(styleVp)
  val initialNodeId: String? = if (lean) null else node.id(styleVp)
  if (lean) {
    if ((renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
      val ver = rememberNodeVersion(viewportState, node).intValue
      if (ver > 0 && nodeRenderFlags != UNKNOWN_RENDER_FLAGS) {
        renderFlags = node.renderFlags(styleVp)
      }
    }
  } else {
    val nodeId = initialNodeId ?: node.id(styleVp)
    if (
      (renderFlags and (RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE or RENDER_FLAG_HAS_CLASS_SELECTORS)) !=
        0L || nodeId.isNotEmpty()
    ) {
      val ver = rememberNodeVersion(viewportState, node).intValue
      if (ver > 0 && nodeRenderFlags != UNKNOWN_RENDER_FLAGS) {
        renderFlags = node.renderFlags(styleVp)
      }
    }
  }
  val canUnmount =
    (renderFlags and RENDER_FLAG_HAS_ANIMATION) != 0L && node.hasUnmountTransition(styleVp)
  val unmountRetention = if (canUnmount) remember(node.handle) { UnmountRetentionState() } else null
  val isHidden =
    (renderFlags and RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY) != 0L && node.hiddenVal(styleVp)
  var isExiting = false
  var onUnmountFinished: (() -> Unit)? = null
  if (isHidden) {
    if (
      unmountRetention == null ||
        !unmountRetention.wasVisible ||
        unmountRetention.settledWhileHidden.value
    ) {
      return
    }
    isExiting = true
    onUnmountFinished = {
      unmountRetention.wasVisible = false
      unmountRetention.settledWhileHidden.value = true
    }
  } else if (unmountRetention != null) {
    unmountRetention.wasVisible = true
    if (unmountRetention.settledWhileHidden.value) {
      unmountRetention.settledWhileHidden.value = false
    }
  }
  // HTML `popover` (see RenderComposeNodeLean).
  if ((renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
    val popoverMode = popoverModeOf(node.popoverMode(styleVp))
    if (popoverMode != null && LocalPopoverContentHandle.current != node.handle) {
      RenderPopoverNode(
        node = node,
        vp = styleVp,
        mode = popoverMode,
        renderFlags = renderFlags,
        stateStore = stateStore,
        onStateChanged = LocalOnStateStoreChanged.current,
      ) {
        RenderComposeNodeInternal(
          node = node,
          viewportState = viewportState,
          stateStore = stateStore,
          modifier = Modifier,
          layoutCache = layoutCache,
          nodeRenderFlags = nodeRenderFlags,
          nodeTypeCode = nodeTypeCode,
          navigationListener = navigationListener,
        )
      }
      return
    }
  }
  LocalRecompositionProbe.current?.let { probe -> SideEffect { probe(node) } }

  val parentInert = LocalInert.current
  if ((renderFlags and RENDER_FLAG_ANY_DECORATION_MASK) == 0L && !parentInert) {
    val finalLayoutModifier =
      if (lean) {
        val probeBounds = LayoutBoundsProbe.enabled
        if (probeBounds || (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
          val viewportId = ScrollRegistry.idFor(viewportState)
          if (ScrollRegistry.hasScrollContainer(viewportId)) {
            val id = initialNodeId ?: node.id(styleVp)
            if (id.isNotEmpty() && (probeBounds || !isCompilerAutoId(id))) {
              modifier.onPlaced { coordinates ->
                ScrollRegistry.registerLayoutCoordinates(viewportId, id, coordinates)
              }
            } else {
              modifier
            }
          } else {
            modifier
          }
        } else {
          modifier
        }
      } else {
        val nodeId = initialNodeId ?: node.id(styleVp)
        val viewportId = if (nodeId.isNotEmpty()) ScrollRegistry.idFor(viewportState) else ""
        if (nodeId.isNotEmpty() && ScrollRegistry.hasScrollContainer(viewportId)) {
          modifier.onPlaced { coordinates ->
            ScrollRegistry.registerLayoutCoordinates(viewportId, nodeId, coordinates)
          }
        } else {
          modifier
        }
      }
    if (
      lean &&
        (renderFlags and RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0L &&
        !ComponentRegistry.hasCustomOverride("TEXT") &&
        viewportState.runtimeScope.componentOverrides.isEmpty()
    ) {
      RenderPlainStaticTextNode(
        node,
        styleVp,
        finalLayoutModifier,
        mayBeInvalidated = (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L,
      )
      return
    }
    val nodeType =
      if (lean && nodeTypeCode in ClientNodeType.entries.indices) {
        ClientNodeType.entries[nodeTypeCode]
      } else if (lean) {
        renderFlagsNodeType(renderFlags, node, styleVp)
      } else {
        node.nodeTypeVal(styleVp)
      }
    val typeKey =
      if (lean) {
        null
      } else if (nodeType == ClientNodeType.CUSTOM) {
        node.customTypeStr(styleVp) ?: ""
      } else {
        nodeType.registryKey
      }
    RenderNodeComponentBody(
      node = node,
      styleVp = styleVp,
      renderFlags = renderFlags,
      nodeType = nodeType,
      nodeId = initialNodeId,
      typeKey = typeKey,
      finalLayoutModifier = finalLayoutModifier,
      contentPaddingModifier = Modifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      parentHandle = parentHandle,
      parentFlags = parentFlags,
      navigationListener = navigationListener,
      layoutDirection = null,
      needsInertProvider = false,
      interactionTextColor = null,
      env = null,
    )
    return
  }

  val nodeType =
    if (lean && nodeTypeCode in ClientNodeType.entries.indices) {
      ClientNodeType.entries[nodeTypeCode]
    } else if (lean) {
      renderFlagsNodeType(renderFlags, node, styleVp)
    } else {
      node.nodeTypeVal(styleVp)
    }
  RenderComposeNodeDecoratedBody(
    node = node,
    styleVp = styleVp,
    viewportState = viewportState,
    stateStore = stateStore,
    modifier = modifier,
    layoutCache = layoutCache,
    parentHandle = parentHandle,
    parentFlags = parentFlags,
    renderFlags = renderFlags,
    nodeType = nodeType,
    parentInert = parentInert,
    initialNodeId = initialNodeId,
    navigationListener = navigationListener,
    env = null,
    isExiting = isExiting,
    onUnmountFinished = onUnmountFinished,
  )
}

@Composable
@NonRestartableComposable
private fun RenderComposeNodeDecoratedBody(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier,
  layoutCache: LayoutCache?,
  parentHandle: Long,
  parentFlags: Long,
  renderFlags: Long,
  nodeType: ClientNodeType,
  parentInert: Boolean,
  initialNodeId: String?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
  isExiting: Boolean = false,
  onUnmountFinished: (() -> Unit)? = null,
) {
  val lean = PerfFlags.leanComposeNode
  val merged = PerfFlags.mergedModifiers
  var cachedNodeId: String? = initialNodeId
  val semanticTag =
    if ((renderFlags and RENDER_FLAG_IS_VOID_ELEMENT) != 0L) node.semanticTagVal(styleVp)
    else SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  val hasActions = (renderFlags and RENDER_FLAG_HAS_ACTIONS) != 0L
  val actionMask = if (hasActions) node.scanCanvasActionTriggers(styleVp, viewportState) else 0
  Log.v {
    "Rendering node id=${cachedNodeId ?: node.id(styleVp)}, type=${nodeType.name}, " +
      "custom=${node.customTypeStr(styleVp)}"
  }

  if ((actionMask and CANVAS_ACTION_ON_APPEAR) != 0) {
    val nodeId = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
    val coroutineScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val activeNamespace = LocalActiveNamespace.current
    val currentContext = LocalContext.current
    val engine = LocalEngine.current
    val activePath = LocalActivePath.current
    val onStateChanged = LocalOnStateStoreChanged.current
    LaunchedEffect(nodeId) {
      val protoOnAppear = node.findProtoAction(styleVp, "onAppear", viewportState = viewportState)
      if (protoOnAppear != null) {
        handleProtoAction(
          action = protoOnAppear,
          stateStore = stateStore,
          viewportState = viewportState,
          scope = coroutineScope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = activeNamespace,
          context = currentContext,
          onStateChanged = onStateChanged,
          engine = engine,
          currentPath = activePath,
          actionKey = "$nodeId:onAppear",
        )
      }
    }
  }

  if ((actionMask and CANVAS_ACTION_ON_DISAPPEAR) != 0) {
    val nodeId = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
    val coroutineScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val activeNamespace = LocalActiveNamespace.current
    val currentContext = LocalContext.current
    val engine = LocalEngine.current
    val activePath = LocalActivePath.current
    val onStateChanged = LocalOnStateStoreChanged.current
    DisposableEffect(nodeId) {
      onDispose {
        val protoOnDisappear =
          node.findProtoAction(styleVp, "onDisappear", viewportState = viewportState)
        if (protoOnDisappear != null) {
          handleProtoAction(
            action = protoOnDisappear,
            stateStore = stateStore,
            viewportState = viewportState,
            scope = coroutineScope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = activeNamespace,
            context = currentContext,
            onStateChanged = onStateChanged,
            engine = engine,
            currentPath = activePath,
            actionKey = "$nodeId:onDisappear",
          )
        }
      }
    }
  }

  // Visibility triggers (STATE_SEMANTICS.md §11): the node measures its own visible ratio.
  val visibilityModifier: Modifier? =
    if ((actionMask and CANVAS_ACTION_VISIBILITY) != 0) {
      val nodeId = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
      val coroutineScope =
        env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
      val activeNamespace = LocalActiveNamespace.current
      val currentContext = LocalContext.current
      val engine = LocalEngine.current
      val activePath = LocalActivePath.current
      val onStateChanged = LocalOnStateStoreChanged.current
      // Keyed by the node id only: the entered state must survive re-renders, or every state
      // change would look like a fresh mount and re-fire `onVisible`.
      val tracker =
        remember(nodeId) {
          VisibilityTracker(
            node.protoActionsList(styleVp, viewportState),
            coroutineScope,
            key = "${System.identityHashCode(viewportState)}:$nodeId",
            viewportKey = System.identityHashCode(viewportState),
          ) { action, event ->
            handleProtoAction(
              action = action,
              stateStore = stateStore,
              viewportState = viewportState,
              scope = coroutineScope,
              navigationListener = navigationListener,
              layoutCache = layoutCache,
              namespace = activeNamespace,
              context = currentContext,
              onStateChanged = onStateChanged,
              engine = engine,
              currentPath = activePath,
              actionKey = "$nodeId:${action.trigger}:${action.intersectionRatio}",
              userInitiated = false,
              event = event,
            )
          }
        }
      DisposableEffect(tracker) { onDispose { tracker.dispose() } }
      Modifier.aetherVisibility(tracker)
    } else {
      null
    }

  val decorated =
    rememberDecoratedNodeModifiers(
      node = node,
      styleVp = styleVp,
      viewportState = viewportState,
      stateStore = stateStore,
      modifier = modifier,
      layoutCache = layoutCache,
      parentHandle = parentHandle,
      renderFlags = renderFlags,
      nodeType = nodeType,
      parentInert = parentInert,
      initialNodeId = cachedNodeId,
      navigationListener = navigationListener,
      env = env,
      lean = lean,
      merged = merged,
      hasActions = hasActions,
      actionMask = actionMask,
      visibilityModifier = visibilityModifier,
      isExiting = isExiting,
      onUnmountFinished = onUnmountFinished,
    )
  cachedNodeId = decorated.cachedNodeId
  val layoutModifier = decorated.layoutModifier
  val contentPaddingModifier = decorated.contentPaddingModifier
  val typedBorder = decorated.typedBorder
  val colorScheme = decorated.colorScheme
  val nodeLayoutDirection = decorated.nodeLayoutDirection
  val isInert = decorated.isInert
  val interactionTextColor = decorated.interactionTextColor
  val boundsFlipOffset = decorated.boundsFlipOffset

  val typeKey =
    if (lean) {
      null
    } else if (nodeType == ClientNodeType.CUSTOM) {
      node.customTypeStr(styleVp) ?: ""
    } else {
      nodeType.registryKey
    }

  val scrollViewportId =
    if (lean && env != null) {
      env.scrollViewportId
    } else if (!lean) {
      val id = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
      if (id.isNotEmpty()) ScrollRegistry.idFor(viewportState) else ""
    } else {
      ScrollRegistry.idFor(viewportState)
    }
  val hasScrollContainer =
    if (lean && env != null) {
      env.hasScrollContainer
    } else {
      scrollViewportId.isNotEmpty() && ScrollRegistry.hasScrollContainer(scrollViewportId)
    }
  val finalLayoutModifier =
    if (hasScrollContainer) {
      val scrollNodeId = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
      if (
        scrollNodeId.isNotEmpty() &&
          (!lean || LayoutBoundsProbe.enabled || !isCompilerAutoId(scrollNodeId))
      ) {
        layoutModifier.onPlaced { coordinates ->
          ScrollRegistry.registerLayoutCoordinates(scrollViewportId, scrollNodeId, coordinates)
        }
      } else {
        layoutModifier
      }
    } else {
      layoutModifier
    }

  // `semantic_tag` HR / BR are void elements on web (html.rs L95-96 -> `<br>` / `<hr>`): they
  // never render children or text, whatever the node type, so they short-circuit the registry.
  when (semanticTag) {
    SemanticTag.SEMANTIC_TAG_HR -> {
      // A painted rule (the `hr` / `.ae-divider` rules fill a 1px box with `--color-border`;
      // `.ae-divider-vertical` makes it 1px wide and stretched) is that box: its size, fill and
      // borders are already in `finalLayoutModifier`, so drawing a native line too would double
      // it, force it horizontal and ignore its colour. "Painted" means a background, a border or a
      // border side; iOS uses the same test (`hrIsPainted`). Size alone paints nothing, so an
      // unpainted rule keeps the native line below, inside its box.
      val paintedRule =
        node.backgroundColorVal(styleVp, viewportState, colorScheme) != null ||
          typedBorder != null ||
          node.borderSidesVal(styleVp, viewportState, colorScheme) != null
      if (paintedRule) {
        Box(modifier = finalLayoutModifier)
        return
      }
      // Unpainted (no stylesheet, or only a size): the UA default, a 1px rule along the top of the
      // box, which spans the container unless a width is set.
      val hrColor = androidx.compose.material3.MaterialTheme.colorScheme.outlineVariant
      Box(modifier = finalLayoutModifier.fillMaxWidth()) {
        HorizontalDivider(modifier = Modifier.fillMaxWidth(), thickness = 1.dp, color = hrColor)
      }
      return
    }
    SemanticTag.SEMANTIC_TAG_BR -> {
      // A line break: an empty, full-width spacer one line tall (TEXT's default line-height is
      // 1.4em of the inherited size).
      val inherited = LocalTextStyle.current.fontSize
      val lineSp =
        if (inherited.isSpecified && inherited.type == androidx.compose.ui.unit.TextUnitType.Sp)
          inherited.value
        else 14f
      val lineHeightDp = with(LocalDensity.current) { (lineSp * 1.4f).sp.toDp() }
      Spacer(modifier = finalLayoutModifier.fillMaxWidth().height(lineHeightDp))
      return
    }
    else -> {}
  }

  val layoutDirection = nodeLayoutDirection
  val needsInertProvider = isInert && !parentInert
  val bodyNodeId =
    if (interactionTextColor != null || !lean) {
      cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
    } else {
      cachedNodeId
    }
  // A node with `BOUNDS_X` / `BOUNDS_Y` tracks hands its FLIP offset to its descendants, whose
  // root-relative positions exclude it (§17.7). Other nodes pay nothing.
  if (boundsFlipOffset != null) {
    CompositionLocalProvider(LocalBoundsAncestorOffset provides boundsFlipOffset) {
      RenderNodeComponentBody(
        node = node,
        styleVp = styleVp,
        renderFlags = renderFlags,
        nodeType = nodeType,
        nodeId = bodyNodeId,
        typeKey = typeKey,
        finalLayoutModifier = finalLayoutModifier,
        contentPaddingModifier = contentPaddingModifier,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        parentHandle = parentHandle,
        parentFlags = parentFlags,
        navigationListener = navigationListener,
        layoutDirection = layoutDirection,
        needsInertProvider = needsInertProvider,
        interactionTextColor = interactionTextColor,
        env = env,
      )
    }
  } else {
    RenderNodeComponentBody(
      node = node,
      styleVp = styleVp,
      renderFlags = renderFlags,
      nodeType = nodeType,
      nodeId = bodyNodeId,
      typeKey = typeKey,
      finalLayoutModifier = finalLayoutModifier,
      contentPaddingModifier = contentPaddingModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      parentHandle = parentHandle,
      parentFlags = parentFlags,
      navigationListener = navigationListener,
      layoutDirection = layoutDirection,
      needsInertProvider = needsInertProvider,
      interactionTextColor = interactionTextColor,
      env = env,
    )
  }
}

/**
 * The builder a CUSTOM node's `custom_type` [name] resolves to: a per-viewport override or a
 * registered component. Never a built-in's builder; built-ins dispatch by node type.
 */
private fun customComponentBuilder(
  name: String,
  viewportState: AetherHostState,
): ComposeComponentBuilder? {
  if (name.isEmpty() || ComponentRegistry.isBuiltInKey(name)) return null
  return viewportState.runtimeScope.componentOverrides[name] ?: ComponentRegistry.getComponent(name)
}

// `@NonRestartableComposable` so it shares its caller's `RecomposeScope` without smart-skipping
// (`UpbNode` is a value class whose `handle` stays constant across in-place arena updates), while
// keeping a single JVM method body instead of duplicating bytecode into callers.
@Composable
@NonRestartableComposable
private fun RenderNodeComponentBody(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  nodeType: ClientNodeType,
  nodeId: String?,
  typeKey: String?,
  finalLayoutModifier: Modifier,
  contentPaddingModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  parentHandle: Long,
  parentFlags: Long,
  navigationListener: NavigationListener?,
  layoutDirection: androidx.compose.ui.unit.LayoutDirection?,
  needsInertProvider: Boolean,
  interactionTextColor: Color?,
  env: LeanRenderEnv?,
) {
  val lean = PerfFlags.leanComposeNode
  val hasSemanticsExtras = (renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L
  val nodeLocaleList = if (hasSemanticsExtras) node.localeListVal(styleVp) else null
  val currentLocaleList = if (env != null) env.aetherLocaleList else LocalAetherLocaleList.current
  val needsLocaleProvider = nodeLocaleList != null && nodeLocaleList != currentLocaleList
  val isAutoDirection = hasSemanticsExtras && node.isAutoLayoutDirectionVal(styleVp)
  val currentTextDirection =
    if (env != null) env.aetherTextDirection else LocalAetherTextDirection.current
  val targetTextDirection =
    when {
      isAutoDirection -> androidx.compose.ui.text.style.TextDirection.Content
      layoutDirection != null -> null
      else -> currentTextDirection
    }
  val needsTextDirectionProvider = targetTextDirection != currentTextDirection
  // Typed `layout_direction` (web `dir="ltr|rtl"`, html.rs L2846-2850) is inherited by the
  // subtree, exactly like the HTML attribute; Row/Text/padding all honour LocalLayoutDirection.
  val currentLayoutDirection =
    if (lean && env != null) env.layoutDirection else LocalLayoutDirection.current
  val needsDirectionProvider = layoutDirection != null && layoutDirection != currentLayoutDirection
  val noOverrides =
    if (lean && env != null) {
      !env.hasCustomComponentOverrides
    } else {
      val runtimeOverrides = viewportState.runtimeScope.componentOverrides
      runtimeOverrides.isEmpty() ||
        runtimeOverrides.keys.none { ComponentRegistry.isBuiltInFastPathType(it) }
    }
  val canUseDirectFastPath =
    lean &&
      !needsDirectionProvider &&
      !needsLocaleProvider &&
      !needsTextDirectionProvider &&
      !needsInertProvider &&
      ((renderFlags and RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE) == 0L || env != null) &&
      noOverrides

  if (canUseDirectFastPath) {
    val prevInteractionTextColor = env?.interactionTextColor
    if (env != null && interactionTextColor != null) {
      val resolvedId = nodeId ?: node.id(styleVp)
      env.interactionTextColor = InteractionTextColor(resolvedId, interactionTextColor)
    }
    var fastPathHandled = false
    when (nodeType) {
      ClientNodeType.BOX ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            !ComponentRegistry.hasCustomOverride("BOX")
        ) {
          RenderBoxNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            parentHandle = parentHandle,
            parentFlags = parentFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
          fastPathHandled = true
        }
      ClientNodeType.STACK,
      ClientNodeType.EACH ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            (!ComponentRegistry.hasCustomOverride("STACK") &&
              !ComponentRegistry.hasCustomOverride("EACH"))
        ) {
          RenderStackNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            parentHandle = parentHandle,
            parentFlags = parentFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
            contentPaddingModifier = contentPaddingModifier,
          )
          fastPathHandled = true
        }
      ClientNodeType.TEXT ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            !ComponentRegistry.hasCustomOverride("TEXT")
        ) {
          if ((renderFlags and RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0L) {
            RenderPlainStaticTextNode(
              node,
              styleVp,
              finalLayoutModifier,
              env,
              mayBeInvalidated = (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L,
            )
          } else {
            RenderTextNode(
              node = node,
              vp = styleVp,
              renderFlags = renderFlags,
              layoutModifier = finalLayoutModifier,
              viewportState = viewportState,
              env = env,
            )
          }
          fastPathHandled = true
        }
      ClientNodeType.BUTTON ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            !ComponentRegistry.hasCustomOverride("BUTTON")
        ) {
          ComponentRegistry.RenderButtonNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
          fastPathHandled = true
        }
      ClientNodeType.IMAGE ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            !ComponentRegistry.hasCustomOverride("IMAGE")
        ) {
          ComponentRegistry.RenderImageNode(
            node = node,
            vp = styleVp,
            renderFlags = renderFlags,
            layoutModifier = finalLayoutModifier,
            viewportState = viewportState,
            layoutCache = layoutCache,
            env = env,
            stateStore = stateStore,
          )
          fastPathHandled = true
        }
      ClientNodeType.SCROLL_VIEW ->
        if (
          (env != null && !env.hasCustomComponentOverrides) ||
            !ComponentRegistry.hasCustomOverride("SCROLL_VIEW")
        ) {
          ComponentRegistry.RenderScrollViewNode(
            node = node,
            vp = styleVp,
            layoutModifier = finalLayoutModifier,
            contentPaddingModifier = contentPaddingModifier,
            viewportState = viewportState,
            stateStore = stateStore,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
          fastPathHandled = true
        }
      else -> {}
    }
    if (env != null) {
      env.interactionTextColor = prevInteractionTextColor
    }
    if (fastPathHandled) return
  }

  val resolvedTypeKey =
    typeKey
      ?: if (nodeType == ClientNodeType.CUSTOM) {
        node.customTypeStr(styleVp) ?: ""
      } else {
        nodeType.registryKey
      }
  val builder =
    if (nodeType == ClientNodeType.CUSTOM) {
      customComponentBuilder(resolvedTypeKey, viewportState)
    } else {
      viewportState.runtimeScope.componentOverrides[resolvedTypeKey]
        ?: ComponentRegistry.get(resolvedTypeKey)
    }
  if (builder != null) {
    if (nodeType == ClientNodeType.CANVAS) {
      Log.v {
        "Canvas builder found for typeKey='$resolvedTypeKey' on node '${nodeId ?: node.id(styleVp)}'"
      }
    }
    if (
      !needsDirectionProvider &&
        !needsLocaleProvider &&
        !needsTextDirectionProvider &&
        !needsInertProvider &&
        ((lean && env != null) ||
          (interactionTextColor == null &&
            (renderFlags and RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE) == 0L))
    ) {
      if (lean && env != null) {
        val prevInteractionTextColor = env.interactionTextColor
        if (interactionTextColor != null) {
          val resolvedId = nodeId ?: node.id(styleVp)
          env.interactionTextColor = InteractionTextColor(resolvedId, interactionTextColor)
        }
        env.invokeCustomBuilder(
          builder = builder,
          node = node,
          layoutModifier = finalLayoutModifier,
          parentHandle = parentHandle,
          contentPaddingModifier = contentPaddingModifier,
        )
        env.interactionTextColor = prevInteractionTextColor
      } else {
        val coroutineScope = LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
        val parent =
          if (parentHandle != INVALID_NODE_HANDLE && parentHandle != 0L) UpbNode(parentHandle)
          else null
        val context =
          ComposeComponentContext(
            viewportState = viewportState,
            stateStore = stateStore,
            scope = coroutineScope,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            parent = parent,
            contentPaddingModifier = contentPaddingModifier,
          )
        builder(node, finalLayoutModifier, context)
      }
    } else {
      val coroutineScope =
        env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
      val parent =
        if (parentHandle != INVALID_NODE_HANDLE && parentHandle != 0L) UpbNode(parentHandle)
        else null
      val context =
        ComposeComponentContext(
          viewportState = viewportState,
          stateStore = stateStore,
          scope = coroutineScope,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          parent = parent,
          contentPaddingModifier = contentPaddingModifier,
        )
      // Leave `context.leanEnv = null` when wrapping `builder` in a `CompositionLocalProvider` so
      // `RenderComposeNodeSingleLean` re-captures `LeanRenderEnv` from the updated
      // CompositionLocals
      // (`LocalInert`, `LocalInteractionTextColor`, `LocalLayoutDirection`,
      // `LocalAetherLocaleList`, `LocalAetherTextDirection`).
      val provided = ArrayList<androidx.compose.runtime.ProvidedValue<*>>(4)
      if (needsInertProvider) provided.add(LocalInert provides true)
      if (needsDirectionProvider && layoutDirection != null) {
        provided.add(LocalLayoutDirection provides layoutDirection)
      }
      if (needsLocaleProvider) provided.add(LocalAetherLocaleList provides nodeLocaleList)
      if (needsTextDirectionProvider) {
        provided.add(LocalAetherTextDirection provides targetTextDirection)
      }
      if (interactionTextColor != null) {
        val resolvedId = nodeId ?: node.id(styleVp)
        provided.add(
          LocalInteractionTextColor provides InteractionTextColor(resolvedId, interactionTextColor)
        )
      } else if ((renderFlags and RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE) != 0L) {
        provided.add(LocalInteractionTextColor provides LocalInteractionTextColor.current)
      }
      CompositionLocalProvider(*provided.toTypedArray()) {
        builder(node, finalLayoutModifier, context)
      }
    }
  } else {
    // The legacy host registry renders CUSTOM nodes only, by `custom_type`.
    val legacyRenderer =
      if (nodeType == ClientNodeType.CUSTOM) CustomComponentRegistry.get(resolvedTypeKey) else null
    if (legacyRenderer != null) {
      val renderingContext =
        RenderingContext(
          viewportState = viewportState,
          stateStore = stateStore,
          renderUpbNode = { childNode, childModifier ->
            RenderComposeNode(
              node = childNode,
              viewportState = viewportState,
              stateStore = stateStore,
              modifier = childModifier,
              parent = node,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
            )
          },
        )
      legacyRenderer(node.customComponentProps(styleVp), node.children, renderingContext)
      return
    }
    val resolvedId = nodeId ?: node.id(styleVp)
    if (nodeType == ClientNodeType.CANVAS) {
      Log.v { "Unresolved canvas builder for typeKey='$resolvedTypeKey' on node '$resolvedId'" }
    }
    Box(
      modifier = finalLayoutModifier.size(100.dp).background(Color.LightGray),
      contentAlignment = androidx.compose.ui.Alignment.Center,
    ) {
      // The type key and node id are server-authored, so they are shown only on a
      // debuggable build. Painting them into a release UI is the same exposure the
      // logging cleanup removed from logcat, just somewhere more visible.
      val label =
        if (RuntimeEnv.debuggable) "Unresolved Node: $resolvedTypeKey [#$resolvedId]"
        else "Unsupported content"
      Text(label, fontSize = 11.sp)
    }
  }
}

/** Registry for custom native Compose components in AetherUX. */
object CustomComponentRegistry {
  private val registry =
    mutableMapOf<
      String,
      @Composable
      (attributes: Map<String, String>, children: List<UpbNode>, context: RenderingContext) -> Unit,
    >()

  internal fun isNotEmpty(): Boolean = registry.isNotEmpty()

  fun register(
    type: String,
    renderer:
      @Composable
      (attributes: Map<String, String>, children: List<UpbNode>, context: RenderingContext) -> Unit,
  ) {
    registry[type] = renderer
  }

  fun get(
    type: String
  ): (@Composable
  (attributes: Map<String, String>, children: List<UpbNode>, context: RenderingContext) -> Unit)? {
    return registry[type]
  }

  fun unregister(type: String) {
    registry.remove(type)
  }

  fun clear() {
    registry.clear()
  }
}

/** Context provided to custom renderers to allow them to render child nodes. */
data class RenderingContext(
  val viewportState: AetherHostState,
  val stateStore: StateStore,
  val renderUpbNode: @Composable (UpbNode, Modifier) -> Unit,
) {
  @Composable
  fun RenderChildren(children: List<UpbNode>, modifier: Modifier = Modifier) {
    for (child in children) {
      renderUpbNode(child, modifier)
    }
  }
}
