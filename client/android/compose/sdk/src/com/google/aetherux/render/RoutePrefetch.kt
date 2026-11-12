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
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onPlaced
import com.google.aetherux.adapter.Telemetry
import com.google.aetherux.adapter.resolveRelativeRouteUrl
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * Modifier detecting when a Composable element becomes placed and attached in the layout hierarchy.
 */
@Composable
fun Modifier.trackImpression(node: UpbNode, vpOverride: Long = 0L): Modifier {
  val vp = if (vpOverride != 0L) vpOverride else LocalViewportHandle.current
  var hasLoggedImpression by remember { mutableStateOf(false) }
  if (hasLoggedImpression) return this

  return this.onPlaced { layoutCoordinates ->
    if (layoutCoordinates.isAttached && !hasLoggedImpression) {
      Telemetry.logImpression(node.id(vp), node.telemetryMetadata(vp), node.loggingPayload(vp))
      hasLoggedImpression = true
    }
  }
}

internal fun resolveRelativeNavigationUrl(targetUrl: String, activeScreenPath: String?): String {
  return resolveRelativeRouteUrl(targetUrl, activeScreenPath)
}

internal data class PrefetchActionInfo(val url: String, val prefetchMode: String)

/**
 * Whether [commands] contains a NAVIGATE command, looking through the containers that can carry one
 * (BATCH, PARALLEL, DELAYED, CONDITIONAL branches, SERVER_ACTION callbacks).
 */
internal fun containsNavigateCommand(commands: List<ClientCommand>): Boolean = commands.any { cmd ->
  when (cmd.type) {
    CommandType.COMMAND_TYPE_NAVIGATE -> true
    CommandType.COMMAND_TYPE_BATCH ->
      cmd.hasBatchParams() && containsNavigateCommand(cmd.batchParams.commandsList)
    CommandType.COMMAND_TYPE_PARALLEL ->
      cmd.hasParallelCommandParams() &&
        containsNavigateCommand(cmd.parallelCommandParams.commandsList)
    CommandType.COMMAND_TYPE_DELAYED ->
      cmd.hasDelayedCommandParams() &&
        cmd.delayedCommandParams.hasCommand() &&
        containsNavigateCommand(listOf(cmd.delayedCommandParams.command))
    CommandType.COMMAND_TYPE_SERVER_ACTION ->
      cmd.hasServerActionParams() &&
        (containsNavigateCommand(cmd.serverActionParams.onSuccessList) ||
          containsNavigateCommand(cmd.serverActionParams.onErrorList))
    CommandType.COMMAND_TYPE_CONDITIONAL ->
      cmd.hasConditionalParams() &&
        (containsNavigateCommand(cmd.conditionalParams.thenCommandsList) ||
          containsNavigateCommand(cmd.conditionalParams.elseCommandsList))
    CommandType.COMMAND_TYPE_CAMERA ->
      cmd.hasCameraParams() &&
        (containsNavigateCommand(cmd.cameraParams.onSuccessList) ||
          containsNavigateCommand(cmd.cameraParams.onErrorList))
    else -> false
  }
}

/**
 * The NAVIGATE target known before dispatch: [ClientNavigateParams.screenId], or a `screen_id_expr`
 * that is a string constant. A data-bound target depends on state at dispatch time, so it is not
 * guessed (and never printed back to source) for prefetching.
 */
private fun staticNavTarget(nav: ClientNavigateParams): String {
  if (!nav.hasScreenIdExpr()) return nav.screenId
  val expr = nav.screenIdExpr
  return if (
    expr.exprKindCase == ClientExpr.ExprKindCase.CONST_EXPR && expr.constExpr.hasStringValue()
  ) {
    expr.constExpr.stringValue
  } else {
    ""
  }
}

internal fun extractNavTargetFromAction(protoAction: ClientAction?): String? {
  if (protoAction == null) return null
  for (cmd in protoAction.commandsList) {
    if (cmd.type == CommandType.COMMAND_TYPE_NAVIGATE && cmd.hasNavigateParams()) {
      val nav = cmd.navigateParams
      val url = staticNavTarget(nav)
      if (url.isNotEmpty()) return url
    }
  }
  return null
}

internal fun extractPrefetchInfoFrom(
  linkNav: TypedLinkNavigation?,
  protoAction: ClientAction?,
): PrefetchActionInfo? {
  if (linkNav != null) {
    if (linkNav.prefetchesInViewport) return PrefetchActionInfo(linkNav.url, PREFETCH_VIEWPORT)
    if (linkNav.prefetchesOnPress) return PrefetchActionInfo(linkNav.url, "hover")
    return PrefetchActionInfo(linkNav.url, "none")
  }
  if (protoAction != null) {
    for (cmd in protoAction.commandsList) {
      if (cmd.type == CommandType.COMMAND_TYPE_NAVIGATE && cmd.hasNavigateParams()) {
        val nav = cmd.navigateParams
        val url = staticNavTarget(nav)
        val prefetch =
          when (nav.prefetchStrategy) {
            PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT -> PREFETCH_VIEWPORT
            PrefetchStrategy.PREFETCH_STRATEGY_HOVER -> "hover"
            PrefetchStrategy.PREFETCH_STRATEGY_NONE -> "none"
            else -> ""
          }
        if (url.isNotEmpty() && prefetch.isNotEmpty()) {
          return PrefetchActionInfo(url, prefetch)
        }
      }
    }
  }
  return null
}

private fun extractPrefetchInfo(
  node: UpbNode,
  vp: Long,
  viewportState: UiViewportState? = null,
): PrefetchActionInfo? {
  val linkNav = node.linkNavigationVal(vp)
  val protoAction =
    if (linkNav == null && node.actionsCount(vp) > 0) {
      node.findProtoAction(vp, "onTap", "onPress", "onClick", viewportState = viewportState)
    } else {
      null
    }
  return extractPrefetchInfoFrom(linkNav, protoAction)
}

/**
 * The only prefetch strategy that warms a route from the render tree.
 *
 * The ladder is `none < hover < viewport`: `none` never warms, and `hover` has no trigger on
 * Android because there is no pointer-hover phase. The authoring aliases - `eager`, `render`, bare
 * `true` - are normalized to this one token by the compilers, so no other spelling ever reaches a
 * client. Matching any of them here would be dead code implying the alias set is a runtime concern.
 */
internal const val PREFETCH_VIEWPORT = "viewport"

/**
 * Shared bookkeeping for route prefetch, so that a screen full of links behaves like the web
 * runtime rather than firing one unbounded coroutine per node.
 *
 * Mirrors `client/web/runtime/src/plugins/route_cache.ts`, which keeps a set of already-prefetched
 * routes alongside a hard cap on concurrent prefetches.
 */
internal class PrefetchCoordinator {
  private val claimed = java.util.concurrent.ConcurrentHashMap<String, Boolean>()
  private val slots = kotlinx.coroutines.sync.Semaphore(MAX_CONCURRENT_PREFETCH)

  /**
   * Takes permanent ownership of prefetching [url], returning false if another node already owns
   * it.
   *
   * Dedupe only. The concurrency cap is applied separately by [withSlot], so a claim is never
   * handed back and a URL is warmed at most once per screen.
   */
  fun claim(url: String): Boolean = claimed.putIfAbsent(url, true) == null

  /**
   * Runs [block] holding one of the [MAX_CONCURRENT_PREFETCH] slots, suspending until one frees up.
   *
   * Queues rather than drops. Dropping on a full cap would rely on the node being re-positioned
   * later to get a second chance, and that is not guaranteed: a link revealed by a layout change
   * rather than a scroll may never fire `onGloballyPositioned` again.
   */
  suspend fun withSlot(block: suspend () -> Unit) {
    slots.acquire()
    try {
      block()
    } finally {
      slots.release()
    }
  }

  companion object {
    /** Matches MAX_CONCURRENT_PREFETCH in the web runtime's route_cache.ts. */
    const val MAX_CONCURRENT_PREFETCH = 2
  }
}

/**
 * Scoped per rendered screen where a provider exists, so navigating to a new screen re-arms
 * prefetching for the links on it. The default instance is a process-wide fallback for render paths
 * that do not provide one, which matches the module-scoped set the web runtime uses.
 */
internal val LocalPrefetchCoordinator = staticCompositionLocalOf { PrefetchCoordinator() }

/** The work itself, kept out of the modifier; failures are logged, not thrown. */
internal suspend fun runPrefetch(
  prefetchPath: String,
  templateId: String,
  dataPayloadExpr: String?,
  stateStore: StateStore,
  layoutCache: LayoutCache,
) {
  try {
    val resolvedPayload =
      if (dataPayloadExpr != null) {
        if (dataPayloadExpr.startsWith("state.")) {
          val stateKey = dataPayloadExpr.substring("state.".length)
          val stateVal = stateStore.getState(stateKey) ?: ""
          encodeSingleStateDeltaProto(stateKey, stateVal)
        } else {
          dataPayloadExpr.toByteArray()
        }
      } else {
        ByteArray(0)
      }

    Log.v { "Pre-deriving layout for path=$prefetchPath template=$templateId" }
    preDeriveLayout(
      prefetchPath,
      templateId,
      resolvedPayload, // Direct ByteArray!
      stateStore,
      layoutCache,
    )
  } catch (e: Exception) {
    // Not silent: a prefetch that can never succeed - for instance a route the
    // engine has not registered yet - should say so at least once.
    Log.w("Prefetch failed to pre-derive a layout: ${e.message}")
    Log.v { "Prefetch failure was for path=$prefetchPath" }
  }
}

@Composable
internal fun Modifier.trackPrefetch(
  node: UpbNode,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  scope: kotlinx.coroutines.CoroutineScope,
  resolvedPrefetchInfo: PrefetchActionInfo? = null,
  env: LeanRenderEnv? = null,
): Modifier {
  // All composable calls happen unconditionally, before any early return, so the
  // remember slots stay stable across recompositions.
  val vp = env?.vp ?: LocalViewportHandle.current
  val prefetchInfo =
    resolvedPrefetchInfo
      ?: extractPrefetchInfo(node, vp, env?.viewportState ?: LocalViewportState.current)
  val coordinator = env?.prefetchCoordinator ?: LocalPrefetchCoordinator.current
  // Keyed on the URL: a recycled slot that now hosts a different link re-arms.
  var hasPrefetched by remember(prefetchInfo?.url) { mutableStateOf(false) }

  if (hasPrefetched) return this
  if (layoutCache == null) return this
  if (prefetchInfo == null) return this
  if (prefetchInfo.prefetchMode != PREFETCH_VIEWPORT) return this
  val prefetchPath = prefetchInfo.url
  val templateId = prefetchInfo.url
  val dataPayloadExpr =
    node.componentProp(vp, "prefetch_data_payload")
      ?: node.componentProp(vp, "prefetch-data-payload")

  return this.onGloballyPositioned { layoutCoordinates ->
    // onGloballyPositioned fires on placement, not on visibility, so a link far
    // down a scrolling column would otherwise prefetch on first paint.
    // boundsInWindow() clips against every clipping parent and the window, and
    // collapses to Rect.Zero when nothing is on screen, so a non-zero area here
    // is a genuine viewport intersection. Scrolling re-places the node and
    // re-fires this callback, which is what arms an off-screen link later.
    if (!layoutCoordinates.isAttached || hasPrefetched) return@onGloballyPositioned
    val visible = layoutCoordinates.boundsInWindow()
    if (visible.width <= 0f || visible.height <= 0f) return@onGloballyPositioned
    if (!coordinator.claim(prefetchPath)) return@onGloballyPositioned
    hasPrefetched = true
    scope.launch(kotlinx.coroutines.Dispatchers.IO) {
      coordinator.withSlot {
        RoutePrefetch.warm(prefetchPath, stateStore, layoutCache)
        runPrefetch(prefetchPath, templateId, dataPayloadExpr, stateStore, layoutCache)
      }
    }
  }
}

/**
 * The route a tap on [node] navigates to, if it is knowable before the tap: the typed link, the
 * node's URL, or the first NAVIGATE command of its tap action. Used to warm the route on press.
 */
@Composable
fun extractNavTarget(node: UpbNode): String? {
  val vp = LocalViewportHandle.current
  // The link target only: an image's or a video's `url` is its source, not a route.
  val attrNav = node.linkNavigationVal(vp)?.url
  if (!attrNav.isNullOrEmpty()) return attrNav
  if (node.actionsCount(vp) == 0) return null
  val protoAction =
    node.findProtoAction(
      vp,
      "onTap",
      "onPress",
      "onClick",
      viewportState = LocalViewportState.current,
    ) ?: return null
  return extractNavTargetFromAction(protoAction)
}
