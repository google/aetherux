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

// Moved from UiViewportCanvas.kt / ComponentRegistry.kt unchanged, including their IO dispatch.
@file:Suppress("GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.content.Context
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.Telemetry
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

// The non-UI part of a node's tap pipeline. The Compose renderer (RenderComposeNodeDecoratedBody's
// `detectTapGestures`, RenderButtonNode's `onClick`) and the flat host view (FlatNodeActions) both
// call these functions, so a tap runs the same actions in both renderers. Nothing here reads
// composition state: everything the composition supplies is passed in.

/**
 * Commits the focused text field's draft before a tap or click runs its action, as a browser does
 * when a click blurs the field: the bound state is written and the field's `onChange` fires (once,
 * deduplicated against the field's last commit), so the handler reads the value the user typed.
 * Tapping another node in Compose does not blur the field by itself.
 */
internal fun flushLiveFormDrafts(viewportState: UiViewportState) {
  viewportState.flushPendingInputCommit()
}

/**
 * The `onTap` of a node's tap gesture: logs the click, runs the node's `onTap` / `onPress` /
 * `onClick` action, then its typed link navigation unless the action already navigates.
 *
 * [eagerTapAction] is the action resolved at composition time, if any; otherwise the action is
 * looked up here when [hasTapAction] is set. [linkNav] is null for BUTTON nodes, whose link is run
 * by [performButtonClick].
 */
internal fun performNodeTap(
  node: UpbNode,
  vp: Long,
  tapNodeId: String,
  hasTapAction: Boolean,
  eagerTapAction: ClientAction?,
  linkNav: TypedLinkNavigation?,
  stateStore: StateStore,
  viewportState: UiViewportState,
  scope: CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  context: Context,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  currentPath: String,
  /** `$event` of the tap: `x` / `y` relative to the node, in dp (STATE_SEMANTICS.md §10). */
  event: InteractionEvent? = null,
) {
  val clickTelemetry =
    Telemetry.logClick(tapNodeId, node.telemetryMetadata(vp), node.loggingPayload(vp))
  flushLiveFormDrafts(viewportState)
  val tapAction =
    eagerTapAction
      ?: if (hasTapAction) {
        node.findProtoAction(vp, "onTap", "onPress", "onClick")
      } else {
        null
      }
  if (tapAction != null) {
    handleProtoAction(
      action = tapAction,
      stateStore = stateStore,
      viewportState = viewportState,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = namespace,
      context = context,
      onStateChanged = onStateChanged,
      engine = engine,
      currentPath = currentPath,
      actionKey = "$tapNodeId:onTap",
      event = event,
      telemetry = clickTelemetry,
    )
  }
  // A tap action that already navigates owns the navigation; the typed link only fires when it
  // does not.
  val tapHasNav = tapAction != null && containsNavigateCommand(tapAction.commandsList)
  if (linkNav != null && !tapHasNav) {
    performTypedNavigation(
      nav = linkNav,
      androidContext = context,
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = namespace,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = currentPath,
      telemetry = clickTelemetry,
    )
  }
}

/** The `onLongPress` of a node's tap gesture: runs its `onLongPress` / `onContextMenu` action. */
internal fun performNodeLongPress(
  node: UpbNode,
  vp: Long,
  tapNodeId: String,
  stateStore: StateStore,
  viewportState: UiViewportState,
  scope: CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  context: Context,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  currentPath: String,
  event: InteractionEvent? = null,
): Boolean {
  val longPressAction = node.findProtoAction(vp, "onLongPress", "onContextMenu") ?: return false
  val longPressTelemetry =
    Telemetry.logInteraction(
      tapNodeId,
      "LONG_PRESS",
      node.telemetryMetadata(vp),
      node.loggingPayload(vp),
    )
  handleProtoAction(
    action = longPressAction,
    stateStore = stateStore,
    viewportState = viewportState,
    scope = scope,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    namespace = namespace,
    context = context,
    onStateChanged = onStateChanged,
    engine = engine,
    currentPath = currentPath,
    actionKey = "$tapNodeId:onLongPress",
    event = event,
    telemetry = longPressTelemetry,
  )
  return true
}

/**
 * The start of a press on a node with a tap gesture: warms the route of [linkNav] (when it
 * prefetches on press) or resolves the asset of [navTarget]. Returns the job, which the caller
 * cancels when the press does not end in a release.
 */
internal fun startNodePressPrefetch(
  linkNav: TypedLinkNavigation?,
  navTarget: String?,
  scope: CoroutineScope,
  prefetchCoordinator: PrefetchCoordinator,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
): Job? =
  if (linkNav != null && linkNav.prefetchesOnPress && prefetchCoordinator.claim(linkNav.url)) {
    scope.launch(Dispatchers.IO) {
      prefetchCoordinator.withSlot { RoutePrefetch.warm(linkNav.url, stateStore, layoutCache) }
    }
  } else if (navTarget != null && navTarget.isNotEmpty() && layoutCache != null) {
    scope.launch(Dispatchers.IO) { layoutCache.resolveAsset(navTarget) }
  } else {
    null
  }

/**
 * The `onClick` of a BUTTON node: form reset (`buttonTypeCode == 3`) or submit (`2`), then the
 * button's `onPress` / `onClick` / `onTap` action, then its typed link navigation. Returns true if
 * any of these ran.
 *
 * [eagerTargetFormId] is the owning form resolved at composition time, if any. [hasClickActions]
 * and [nav] are the composition-time gates (see RenderButtonNode).
 */
internal fun performButtonClick(
  node: UpbNode,
  vp: Long,
  buttonTypeCode: Int,
  eagerTargetFormId: String?,
  hasClickActions: Boolean,
  nav: TypedLinkNavigation?,
  stateStore: StateStore,
  viewportState: UiViewportState,
  scope: CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  context: Context,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  currentPath: String,
): Boolean {
  var ran = false
  val targetFormId = eagerTargetFormId ?: node.owningFormId(vp)
  if (buttonTypeCode == 3) {
    viewportState.formContext[targetFormId]?.clear()
    forEachFormMember(targetFormId, vp) { member ->
      val bindKey = member.formFieldStateKey(vp)
      if (bindKey != null) {
        writeControlState(stateStore, viewportState, bindKey, member.textValueStr(vp) ?: "")
      }
    }
    onStateChanged?.invoke()
    ran = true
  } else if (buttonTypeCode == 2) {
    flushLiveFormDrafts(viewportState)
    // The JSON object `SERIALIZE_FORM` produces, under the key web and iOS use.
    val json =
      formDataJson(
        collectFormData(targetFormId, viewportState, stateStore, viewportState.isTrusted)
      )
    writeControlState(stateStore, viewportState, "__form_${targetFormId}", json)
    ran = true
    // The node whose `onSubmit` fires: the one the target id names, else the enclosing `<form>`.
    val formNode =
      upbFindById(vp, targetFormId).takeIf { it.isValid }
        ?: node.enclosingFormNode(vp).takeIf { it.isValid }
    val formProtoSubmit = formNode?.findProtoAction(vp, "onSubmit", viewportState = viewportState)
    if (formNode != null && formProtoSubmit != null) {
      handleProtoAction(
        action = formProtoSubmit,
        stateStore = stateStore,
        scope = scope,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
        namespace = namespace,
        context = context,
        onStateChanged = onStateChanged,
        engine = engine,
        viewportState = viewportState,
        currentPath = currentPath,
        actionKey = "${formNode.id(vp)}:onSubmit",
        // HTML: the submitter's `formenctype` overrides its form's `enctype`.
        formEncType = node.formEncType(vp).takeIf { it != 0 } ?: formNode.formEncType(vp),
      )
    }
    // An agent tool waiting for the user to submit this form (`AgentTools`).
    if (formNode != null) AgentTools.onFormSubmitted(viewportState, formNode.id(vp))
  }
  val protoClickAction =
    if (hasClickActions) {
      node.findProtoAction(vp, "onPress", "onClick", "onTap", viewportState = viewportState)
    } else {
      null
    }
  val willRun = ran || protoClickAction != null || nav != null
  val clickTelemetry =
    if (!willRun) {
      null
    } else if ((node.renderFlags(vp) and RENDER_FLAG_HAS_LOGGING) != 0L) {
      Telemetry.logClick(node.id(vp), node.telemetryMetadata(vp), node.loggingPayload(vp))
    } else {
      Telemetry.createEvent(
        elementId = node.id(vp),
        actionType = "CLICK",
        metadata = node.telemetryMetadata(vp),
        payload = node.loggingPayload(vp),
      )
    }
  if (protoClickAction != null) {
    flushLiveFormDrafts(viewportState)
    handleProtoAction(
      action = protoClickAction,
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = namespace,
      context = context,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = currentPath,
      actionKey = "${node.id(vp)}:onClick",
      telemetry = clickTelemetry,
    )
    ran = true
  }
  if (nav != null) {
    performTypedNavigation(
      nav = nav,
      androidContext = context,
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = namespace,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = currentPath,
      telemetry = clickTelemetry,
    )
    ran = true
  }
  // `popovertarget`: the button's activation behavior, after its click handler as in the DOM.
  if (performPopoverTargetAction(node, vp, stateStore, onStateChanged)) {
    ran = true
  }
  return ran
}

/** The `$event` of a pointer gesture at [offset] (px, relative to the node): `x` / `y` in dp. */
internal fun tapEvent(
  offset: androidx.compose.ui.geometry.Offset,
  density: Float,
): InteractionEvent = InteractionEvent.of("x" to offset.x / density, "y" to offset.y / density)
