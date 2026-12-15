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

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import com.google.aetherux.adapter.NavigationListener
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

internal fun ComponentRegistry.registerNavigationComponents() {
  val screenBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    val parentConfig = LocalScreenData.current
    val prefetchDefault =
      when (node.prefetchStrategyVal(vp)) {
        PrefetchStrategy.PREFETCH_STRATEGY_NONE -> "none"
        PrefetchStrategy.PREFETCH_STRATEGY_HOVER -> "hover"
        PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT -> "viewport"
        else -> parentConfig.prefetchDefault
      }
    val mode = node.componentProp("mode") ?: parentConfig.mode
    val newConfig = ScreenData(prefetchDefault, mode)

    androidx.compose.runtime.CompositionLocalProvider(LocalScreenData provides newConfig) {
      val hasPrimaryAction = hasAndroidPrimaryActionSlot(node, vp, context.viewportState)
      if (hasPrimaryAction) {
        Box(modifier = layoutModifier.fillMaxSize()) {
          node.forEachChild(vp) { child ->
            RenderComposeNodeSingle(
              node = child,
              viewportState = context.viewportState,
              stateStore = context.stateStore,
              modifier = androidx.compose.ui.Modifier,
              parent = node,
              layoutCache = context.layoutCache,
              navigationListener = context.navigationListener,
            )
          }
          Box(modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) {
            RenderAndroidPrimaryActionFab(node = node, vp = vp, context = context)
          }
        }
      } else {
        // A nested SCREEN emits its children straight into the parent's layout.
        node.forEachChild(vp) { child ->
          RenderComposeNodeSingle(
            node = child,
            viewportState = context.viewportState,
            stateStore = context.stateStore,
            modifier = androidx.compose.ui.Modifier,
            parent = node,
            layoutCache = context.layoutCache,
            navigationListener = context.navigationListener,
          )
        }
      }
    }
  }

  register("SCREEN", screenBuilder)

  // NodeType.APP_BAR: a STACK (direction / gap / alignment / sizing from the node) with the
  // header's primary-action affordance as its last flex item, as the web renders the slot.
  val appBarBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
    val hasPrimaryAction = hasAndroidPrimaryActionSlot(node, vp, context.viewportState)
    RenderBuiltInStack(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      context = context,
      trailingItem =
        if (hasPrimaryAction) {
          { RenderAndroidPrimaryActionFab(node = node, vp = vp, context = context) }
        } else {
          null
        },
    )
  }

  register("APP_BAR", appBarBuilder)

  // NodeType.DIALOG_ACTIONS: the dialog's button row, the node's plain STACK, except that a
  // [primary, dismiss] pair shows dismiss-first so the primary button is last, as on the web.
  val dialogActionsBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
    val swap =
      node.childCount(vp) == 2 &&
        isAndroidPrimaryDialogButton(node.child(vp, 0), vp) &&
        !isAndroidPrimaryDialogButton(node.child(vp, 1), vp)
    RenderBuiltInStack(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      context = context,
      swapChildPair = swap,
    )
  }

  register("DIALOG_ACTIONS", dialogActionsBuilder)

  register("ROUTE") { node, layoutModifier, context ->
    Box(modifier = layoutModifier.fillMaxSize()) {
      for (child in node.children) {
        RenderComposeNode(
          node = child,
          viewportState = context.viewportState,
          stateStore = context.stateStore,
          modifier = Modifier,
          parent = node,
          layoutCache = context.layoutCache,
          navigationListener = context.navigationListener,
        )
      }
    }
  }

  register("ROUTER") { node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    val engine =
      LocalEngine.current
        ?: context.viewportState?.getOrCreateEngine(context.stateStore, context.layoutCache)
        ?: remember(context.stateStore, context.layoutCache) {
          AotEngine(context.stateStore, context.layoutCache)
        }
    val router = remember(engine) { engine.getRouter() }
    val initialRoute =
      node.componentProp(vp, "initialRoute")
        ?: node.componentProp(vp, "initialPath")
        ?: node.componentProp(vp, "initial-path")
        ?: "/home"
    val onStateChanged = LocalOnStateStoreChanged.current
    val activeRouteState = remember(node.id) { mutableStateOf(initialRoute) }

    LaunchedEffect(node.id) {
      Log.v {
        "Router element id=${node.id} initialRoute='$initialRoute'" +
          " childrenCount=${node.children.size}"
      }

      fun findRouteNodes(inputNode: UpbNode, results: MutableList<UpbNode>) {
        val currentNode = inputNode

        val isRouteType = currentNode.nodeTypeVal(vp) == ClientNodeType.ROUTE
        val pathAttr =
          currentNode.urlStr(vp)
            ?: currentNode.componentProp(vp, "path")
            ?: currentNode.componentProp(vp, "route_path")
            ?: currentNode.componentProp(vp, "pathAttr")
            ?: ""

        val isRouteNode = isRouteType || pathAttr.isNotEmpty()

        if (isRouteNode && pathAttr.isNotEmpty()) {
          results.add(currentNode)
        } else {
          for (c in currentNode.children) {
            findRouteNodes(c, results)
          }
        }
      }

      val routeNodes = mutableListOf<UpbNode>()
      findRouteNodes(node, routeNodes)
      Log.v { "Router found ${routeNodes.size} route nodes under ${node.id}" }

      for (child in routeNodes) {
        val pathAttr =
          child.urlStr(vp)
            ?: child.componentProp(vp, "path")
            ?: child.componentProp(vp, "route_path")
            ?: child.componentProp(vp, "pathAttr")
            ?: ""
        val path = pathAttr.trim()
        val title = child.nodeTitleStr(vp) ?: ""

        try {
          val childFb = context.viewportState.getRouteEnvelope(child.id, "route_$path", title)
          if (childFb.isNotEmpty()) {
            val cleanPath = path.removePrefix("/")
            // A `<Route>` is part of the screen that declares it, and runs under its trust.
            val declaring = context.viewportState.routeTrust()
            fun trustFor(route: String) =
              AetherHostState.RouteTrust(declaring.isTrusted, declaring.allowedRpc, route)
            router.registerRoute(cleanPath, childFb, trustFor(cleanPath))
            router.registerRoute("/$cleanPath", childFb, trustFor("/$cleanPath"))
            context.stateStore.setState("_aether_known_routes.$cleanPath", "true")
            context.stateStore.setState("_aether_known_routes./$cleanPath", "true")
            Log.v {
              "Registered router route path='$cleanPath' and '/$cleanPath'" +
                " (envelope bytes=${childFb.size}) title='$title'"
            }
          }
        } catch (e: Exception) {
          // A route that fails to build here is simply absent from the
          // router, so navigating to it later fails with nothing to explain
          // why. This went to stderr, which Android discards, so the only
          // symptom was a dead link.
          Log.e("Failed to build a route layout", e)
          Log.v { "Failed route layout build was for path '$path'" }
        }
        if (title.isNotEmpty()) {
          context.stateStore.setState("_aether_route_titles.$path", title)
        }
      }

      try {
        router.bootstrapNavigation(initialRoute)
        router.pollNavigationCommands()
        context.stateStore.setState("sys.initial_route", initialRoute)
        context.stateStore.setState("sys.active_route", initialRoute)
        activeRouteState.value = initialRoute
        Log.v { "Bootstrapped router navigation to initialRoute='$initialRoute'" }
      } catch (e: Exception) {
        val altRoute =
          if (initialRoute.startsWith("/")) initialRoute.removePrefix("/") else "/$initialRoute"
        try {
          router.bootstrapNavigation(altRoute)
          router.pollNavigationCommands()
          context.stateStore.setState("sys.initial_route", altRoute)
          context.stateStore.setState("sys.active_route", altRoute)
          activeRouteState.value = altRoute
          Log.v { "Bootstrapped router navigation to altRoute='$altRoute'" }
        } catch (e2: Exception) {
          Log.e("Failed to bootstrap router navigation", e2)
        }
      }
      onStateChanged?.invoke()
    }

    val activePath =
      context.stateStore.observeState("sys.active_route").value ?: activeRouteState.value
    val cleanActivePath = activePath.removePrefix("/")

    val routeNodes =
      remember(node.id) {
        val list = mutableListOf<UpbNode>()
        fun findRouteNodes(inputNode: UpbNode) {
          val currentNode = inputNode
          val isRouteType = currentNode.nodeTypeVal(vp) == ClientNodeType.ROUTE
          val pathAttr =
            currentNode.urlStr(vp)
              ?: currentNode.componentProp(vp, "path")
              ?: currentNode.componentProp(vp, "route_path")
              ?: currentNode.componentProp(vp, "pathAttr")
              ?: ""

          val isRouteNode = isRouteType || pathAttr.isNotEmpty()

          if (isRouteNode && pathAttr.isNotEmpty()) {
            list.add(currentNode)
          } else {
            for (c in currentNode.children) {
              findRouteNodes(c)
            }
          }
        }
        findRouteNodes(node)
        list
      }

    val matchingRouteNode =
      routeNodes.find { r ->
        val p = (r.urlStr(vp) ?: r.componentProp(vp, "path") ?: "").removePrefix("/")
        p == cleanActivePath
      } ?: routeNodes.firstOrNull()

    Box(modifier = layoutModifier.fillMaxSize()) {
      if (matchingRouteNode != null) {
        RenderComposeNode(
          node = matchingRouteNode,
          viewportState = context.viewportState,
          stateStore = context.stateStore,
          modifier = Modifier.fillMaxSize(),
          parent = node,
          layoutCache = context.layoutCache,
          navigationListener = context.navigationListener,
        )
      } else {
        for (child in node.children) {
          RenderComposeNode(
            node = child,
            viewportState = context.viewportState,
            stateStore = context.stateStore,
            modifier = Modifier.fillMaxSize(),
            parent = node,
            layoutCache = context.layoutCache,
            navigationListener = context.navigationListener,
          )
        }
      }
    }
  }

  val dialogBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val visibleAst = node.typedStateBindings["visibleKey"] ?: node.typedStateBindings["visible"]
    // A row's `visible` expression: the core evaluated it into the visible key (STATE_SEMANTICS.md
    // §7); the key isn't a state key here.
    val boundKey =
      if (visibleAst != null && visibleAst.hasStateKey()) visibleAst.stateKey else null
    // A literal `open`, or one the core evaluated from an expression (`open={a && b}`), puts the
    // value on the visible key instead of a state key's name.
    val literalVisible = boundKey == null && node.visibleKeyIsLiteral(vp)
    val keyIsValue = literalVisible || node.visibilityReadsRowScope(vp)
    val stateKey: String? = if (keyIsValue) null else boundKey ?: node.visibleKeyStr(vp)

    val commandOpen = context.stateStore.observeState("dialog.${node.id}.open").value
    // A value-driven dialog (literal, expression or row `open`) has no state key to write on
    // dismiss: a dismiss closes it until its value turns false and then true again, as a
    // browser's `<dialog>` does.
    val valueOpen = keyIsValue && isTruthyVisibility(node.visibleKeyStr(vp))
    val dismissedValueOpen = remember(node.id.ifEmpty { node.handle }) { mutableStateOf(false) }
    SideEffect { if (!valueOpen && dismissedValueOpen.value) dismissedValueOpen.value = false }
    val visibleStr =
      if (literalVisible) {
        // A targeted open command still opens it.
        if ((valueOpen && !dismissedValueOpen.value) || commandOpen == "true") "true" else "false"
      } else if (keyIsValue) {
        if (valueOpen && !dismissedValueOpen.value) "true" else "false"
      } else if (!stateKey.isNullOrEmpty()) {
        context.observeControlState(stateKey).value ?: "false"
      } else {
        commandOpen
          ?: node.visibleStr(vp)
          ?: "false"
      }

    val isOpen = visibleStr == "true"
    // Typed only (`optional bool` presence: unset defaults to true on both Web and Android).
    val modalStateOverride = context.stateStore.observeState("dialog.${node.id}.modal").value
    val isModal =
      when (modalStateOverride) {
        "true" -> true
        "false" -> false
        else -> node.upb(vp).dialogModalVal(vp)
      }
    val isDismissible = node.upb(vp).dialogDismissibleVal(vp)
    val backdropBlur = node.upb(vp).dialogBackdropBlurVal(vp) ?: 0
    val presentation = node.upb(vp).dialogPresentationVal(vp)
    val autoDismissMs = node.upb(vp).dialogAutoDismissMsVal(vp)
    val scrimOpacity = node.upb(vp).dialogScrimOpacityVal(vp)
    val peekFraction = node.upb(vp).dialogSheetPeekFractionVal(vp)
    val sheetDetents = node.upb(vp).dialogSheetDetentsVal(vp)
    val sheetDetentKey = node.upb(vp).dialogSheetDetentKeyVal(vp)
    val sheetDragIndicator = node.upb(vp).dialogSheetDragIndicatorVal(vp)
    val sheetBgUpTo = node.upb(vp).dialogSheetBackgroundInteractionUpToVal(vp)
    val isBottomSheet = presentation == 2
    val effectiveDetentCount =
      if (sheetDetents.isNotEmpty()) sheetDetents.size
      else if (peekFraction != null && peekFraction > 0f && peekFraction < 1f) 2
      else 1
    var activeDetentIndex by
      remember(node.id, sheetDetentKey, effectiveDetentCount) {
        val fromState =
          sheetDetentKey?.let { context.stateStore.getState(it)?.toIntOrNull() } ?: 0
        mutableStateOf(SheetDetentMath.clampDetentIndex(fromState, effectiveDetentCount))
      }
    if (isBottomSheet && sheetDetentKey != null) {
      DisposableEffect(sheetDetentKey, context.stateStore, effectiveDetentCount) {
        val listener =
          object : StateStore.StateChangeListener {
            override fun onStateChanged(changedKey: String, value: String) {
              if (changedKey != sheetDetentKey) return
              val idx = value.toIntOrNull() ?: return
              val clamped = SheetDetentMath.clampDetentIndex(idx, effectiveDetentCount)
              if (clamped != activeDetentIndex) {
                activeDetentIndex = clamped
              }
            }
          }
        context.stateStore.registerListener(listener)
        onDispose { context.stateStore.removeListener(listener) }
      }
    }
    val selectDetent: (Int) -> Unit = { idx ->
      val clamped = SheetDetentMath.clampDetentIndex(idx, effectiveDetentCount)
      activeDetentIndex = clamped
      if (sheetDetentKey != null) {
        context.writeControlState(sheetDetentKey, clamped.toString())
      }
    }
    val showDragIndicator =
      SheetDetentMath.showDragIndicator(sheetDragIndicator, effectiveDetentCount, apple = false)
    val allowBackgroundInteraction =
      SheetDetentMath.allowsBackgroundInteraction(isModal, activeDetentIndex, sheetBgUpTo)

    val dismissCoroutineScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val dismissNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val dismissOnStateChanged =
      if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val dismissAndroidContext = env?.androidContext ?: LocalContext.current
    val dismissEngine = if (env != null) env.engine else LocalEngine.current
    val dismissActivePath = env?.activePath ?: LocalActivePath.current

    val hasDismissHandlers = hasAndroidOverlayDismissActions(node, vp, context)
    val isControlledValueDialog = hasDismissHandlers && stateKey.isNullOrEmpty() && valueOpen
    val requestClose: () -> Unit = {
      if (!isControlledValueDialog) {
        if (node.id.isNotEmpty()) {
          OpenDialogStack.onClose(node.id)
        }
        if (valueOpen) {
          dismissedValueOpen.value = true
        }
        // Write default close state before handlers run so a handler's own state write wins.
        if (!stateKey.isNullOrEmpty()) {
          context.writeControlState(stateKey, "false")
        } else if (node.id.isNotEmpty()) {
          context.stateStore.setState("modal.${node.id}.open", "false")
          context.stateStore.setState("dialog.${node.id}.open", "false")
          context.stateStore.setState("${node.id}_visible", "false")
        }
      }
      if (hasDismissHandlers) {
        dispatchAndroidOverlayDismissActions(
          node = node,
          vp = vp,
          context = context,
          coroutineScope = dismissCoroutineScope,
          activeNamespace = dismissNamespace,
          androidContext = dismissAndroidContext,
          onStateChanged = dismissOnStateChanged,
          engine = dismissEngine,
          activePath = dismissActivePath,
        )
      }
    }

    DisposableEffect(node.id, isOpen, presentation, stateKey, valueOpen) {
      if (node.id.isNotEmpty()) {
        if (isOpen) {
          OpenDialogStack.onOpen(
            node.id,
            if (presentation != 0) presentation else 1,
            stateKey,
            onDismiss = { if (valueOpen) dismissedValueOpen.value = true },
          )
        } else {
          OpenDialogStack.onClose(node.id)
        }
      }
      onDispose {
        if (!isOpen && node.id.isNotEmpty()) {
          OpenDialogStack.onClose(node.id)
        }
      }
    }

    if (isOpen && autoDismissMs > 0) {
      LaunchedEffect(node.id, isOpen, autoDismissMs) {
        delay(autoDismissMs.toLong())
        requestClose()
      }
    }

    if (isOpen) {
      if (isBottomSheet && isModal && !allowBackgroundInteraction) {
        val activeSpec = sheetDetents.getOrNull(activeDetentIndex)
        val skipPartiallyExpanded =
          if (sheetDetents.isNotEmpty()) effectiveDetentCount <= 1
          else peekFraction != null && peekFraction >= 1f
        val sheetState =
          androidx.compose.material3.rememberModalBottomSheetState(
            skipPartiallyExpanded = skipPartiallyExpanded,
            confirmValueChange = { targetValue ->
              if (targetValue == androidx.compose.material3.SheetValue.Hidden) {
                if (!isDismissible) {
                  false
                } else if (isControlledValueDialog) {
                  // Controlled sheet: run the handler and let state drive hiding, so the sheet
                  // stays visible if the handler declines to close.
                  requestClose()
                  false
                } else {
                  true
                }
              } else {
                true
              }
            },
          )
        val resolvedScrimColor =
          if (scrimOpacity != null) Color.Black.copy(alpha = scrimOpacity)
          else androidx.compose.material3.BottomSheetDefaults.ScrimColor
        androidx.compose.material3.ModalBottomSheet(
          onDismissRequest = { if (isDismissible) requestClose() },
          sheetState = sheetState,
          scrimColor = resolvedScrimColor,
          dragHandle =
            if (showDragIndicator) {
              { androidx.compose.material3.BottomSheetDefaults.DragHandle() }
            } else {
              null
            },
          properties =
            androidx.compose.material3.ModalBottomSheetProperties(
              shouldDismissOnBackPress = isDismissible
            ),
        ) {
          CompositionLocalProvider(LocalInUnboundedVerticalScroll provides false) {
            val detentModifier =
              when (activeSpec) {
                is SheetDetentSpec.Fraction ->
                  if (activeSpec.value > 0.0 && activeSpec.value < 1.0) {
                    Modifier.fillMaxHeight(activeSpec.value.toFloat())
                  } else {
                    Modifier
                  }
                is SheetDetentSpec.HeightDp -> Modifier.height(activeSpec.dp.dp)
                SheetDetentSpec.FitContent -> Modifier
                null ->
                  if (peekFraction != null && peekFraction > 0f && peekFraction < 1f) {
                    Modifier.fillMaxHeight(peekFraction)
                  } else {
                    Modifier
                  }
              }
            Column(
              modifier =
                layoutModifier
                  .fillMaxWidth()
                  .then(detentModifier)
                  .then(if (backdropBlur > 0) Modifier.blur(backdropBlur.dp) else Modifier)
            ) {
              for (child in node.children) {
                RenderComposeNode(
                  node = child,
                  viewportState = context.viewportState,
                  stateStore = context.stateStore,
                  modifier = Modifier,
                  parent = node,
                  layoutCache = context.layoutCache,
                  navigationListener = context.navigationListener,
                )
              }
              RenderAndroidDialogSemanticActions(
                node = node,
                vp = vp,
                context = context,
                requestClose = requestClose,
              )
            }
          }
        }
      } else if (isBottomSheet) {
        val density = androidx.compose.ui.platform.LocalDensity.current
        val screenHeightDp =
          androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp.toDouble().coerceAtLeast(1.0)
        val resolvedHeights =
          SheetDetentMath.resolveDetents(
            detents = sheetDetents,
            peekFraction = peekFraction?.toDouble(),
            viewportHeight = screenHeightDp,
            contentHeight = screenHeightDp * 0.5,
          )
        val targetHeightDp =
          resolvedHeights.getOrElse(activeDetentIndex) { screenHeightDp }
        var dragDeltaDp by remember(node.id) { mutableStateOf(0.0) }
        val activeHeightDp = (targetHeightDp - dragDeltaDp).coerceIn(0.0, screenHeightDp)
        Popup(
          alignment = Alignment.BottomCenter,
          properties =
            PopupProperties(
              focusable = false,
              dismissOnBackPress = isDismissible,
              dismissOnClickOutside = false,
            ),
          onDismissRequest = { if (isDismissible) requestClose() },
        ) {
          CompositionLocalProvider(LocalInUnboundedVerticalScroll provides false) {
            val heightModifier =
              if (sheetDetents.getOrNull(activeDetentIndex) == SheetDetentSpec.FitContent && dragDeltaDp == 0.0) {
                Modifier
              } else {
                Modifier.height(activeHeightDp.dp)
              }
            Box(
              modifier =
                layoutModifier
                  .fillMaxWidth()
                  .then(heightModifier)
                  .then(if (backdropBlur > 0) Modifier.blur(backdropBlur.dp) else Modifier)
                  .background(
                    aetherColorScheme.surface.copy(alpha = 0.98f),
                    shape = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp),
                  )
                  .pointerInput(isDismissible, resolvedHeights, activeDetentIndex) {
                    val tracker = androidx.compose.ui.input.pointer.util.VelocityTracker()
                    detectVerticalDragGestures(
                      onDragEnd = {
                        val velY = with(density) { tracker.calculateVelocity().y.toDp().value.toDouble() }
                        val curH = (targetHeightDp - dragDeltaDp).coerceIn(0.0, screenHeightDp)
                        val settled =
                          SheetDetentMath.nearestDetent(
                            heights = resolvedHeights,
                            currentHeight = curH,
                            velocityY = velY,
                            apple = false,
                            dismissible = isDismissible,
                          )
                        dragDeltaDp = 0.0
                        tracker.resetTracking()
                        if (settled == null) {
                          if (isDismissible) requestClose()
                        } else {
                          selectDetent(settled)
                        }
                      },
                      onDragCancel = {
                        dragDeltaDp = 0.0
                        tracker.resetTracking()
                      },
                      onVerticalDrag = { change, dragAmount ->
                        tracker.addPosition(change.uptimeMillis, change.position)
                        dragDeltaDp += with(density) { dragAmount.toDp().value.toDouble() }
                      },
                    )
                  }
            ) {
              Column(modifier = Modifier.fillMaxWidth()) {
                if (showDragIndicator) {
                  Box(
                    modifier =
                      Modifier.padding(vertical = 8.dp)
                        .size(width = 36.dp, height = 4.dp)
                        .background(
                          aetherColorScheme.onSurface.copy(alpha = 0.2f),
                          shape = CircleShape,
                        )
                        .align(Alignment.CenterHorizontally)
                  )
                }
                for (child in node.children) {
                  RenderComposeNode(
                    node = child,
                    viewportState = context.viewportState,
                    stateStore = context.stateStore,
                    modifier = Modifier,
                    parent = node,
                    layoutCache = context.layoutCache,
                    navigationListener = context.navigationListener,
                  )
                }
                RenderAndroidDialogSemanticActions(
                  node = node,
                  vp = vp,
                  context = context,
                  requestClose = requestClose,
                )
              }
            }
          }
        }
      } else {
        val children = node.children
        val classSelectors = node.classSelectors
        val hasOverlayScrimBg =
          isModal && isOverlayBackdropScrimColor(node.upb(vp), vp, classSelectors)
        val hasSemanticActions = hasAndroidDialogSemanticActions(node, vp, context)
        val singleChild = if (children.size == 1) children[0] else null
        val fallbackCardBg =
          resolveAndroidDialogCardSurface(
            node = node,
            singleChild = singleChild,
            vp = vp,
            isModal = isModal,
            hasSemanticActions = hasSemanticActions,
            viewportState = context.viewportState,
            colorScheme = aetherColorScheme,
          )
        val dialogAlignment =
          if (classSelectors.any { it == "ae-doc-search-modal" }) {
            Alignment.TopCenter
          } else {
            Alignment.Center
          }
        val dialogTestId = node.testId(vp)
        val dialogTestTagModifier =
          if (dialogTestId.isNotEmpty()) Modifier.testTag(dialogTestId) else Modifier

        Popup(
          alignment = dialogAlignment,
          properties =
            PopupProperties(
              focusable = isModal,
              dismissOnBackPress = isDismissible,
              dismissOnClickOutside = !isModal && isDismissible,
            ),
          onDismissRequest = { if (isDismissible) requestClose() },
        ) {
          CompositionLocalProvider(LocalInUnboundedVerticalScroll provides false) {
            val cardModifier =
              if (fallbackCardBg == null) {
                dialogTestTagModifier.pointerInput(Unit) { detectTapGestures {} }
              } else {
                val dialogWidthDp = node.widthDp(vp, context.viewportState)
                val dialogWidthFraction =
                  node.widthFraction(vp)?.takeIf { !(hasOverlayScrimBg && it == 1f) }
                val dialogMaxWidthDp =
                  node.maxWidthDp(vp, context.viewportState)?.takeIf { !hasOverlayScrimBg }
                val dialogPadding =
                  node.paddingInsets(vp, context.viewportState)?.takeIf { !hasOverlayScrimBg }
                val sizeMod =
                  when {
                    dialogWidthDp != null -> Modifier.width(dialogWidthDp)
                    dialogWidthFraction != null ->
                      Modifier.fillMaxWidth(dialogWidthFraction.coerceIn(0f, 1f))
                    else -> Modifier
                  }.then(
                    if (dialogMaxWidthDp != null) Modifier.widthIn(max = dialogMaxWidthDp)
                    else Modifier
                  )
                val padMod =
                  if (dialogPadding != null) Modifier.applyResolvedEdgeInsets(dialogPadding)
                  else Modifier
                dialogTestTagModifier
                  .then(sizeMod)
                  .shadow(8.dp, RoundedCornerShape(12.dp))
                  .background(fallbackCardBg, shape = RoundedCornerShape(12.dp))
                  .pointerInput(Unit) { detectTapGestures {} }
                  .then(padMod)
              }

            if (isModal) {
              val resolvedScrimAlpha = scrimOpacity ?: 0.4f
              val outerPadding =
                if (dialogAlignment == Alignment.TopCenter) {
                  Modifier.padding(top = 48.dp, start = 16.dp, end = 16.dp, bottom = 24.dp)
                } else {
                  Modifier.padding(16.dp)
                }
              Box(modifier = Modifier.fillMaxSize()) {
                Box(
                  modifier =
                    Modifier.fillMaxSize()
                      .then(if (backdropBlur > 0) Modifier.blur(backdropBlur.dp) else Modifier)
                      .background(Color.Black.copy(alpha = resolvedScrimAlpha))
                      .then(
                        if (isDismissible) {
                          Modifier.clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                          ) {
                            requestClose()
                          }
                        } else {
                          Modifier
                        }
                      )
                )
                Box(
                  modifier = Modifier.fillMaxSize().then(outerPadding),
                  contentAlignment = dialogAlignment,
                ) {
                  Box(modifier = cardModifier) {
                    Column {
                      for (child in children) {
                        RenderComposeNode(
                          node = child,
                          viewportState = context.viewportState,
                          stateStore = context.stateStore,
                          modifier = Modifier,
                          parent = node,
                          layoutCache = context.layoutCache,
                          navigationListener = context.navigationListener,
                        )
                      }
                      RenderAndroidDialogSemanticActions(
                        node = node,
                        vp = vp,
                        context = context,
                        requestClose = requestClose,
                      )
                    }
                  }
                }
              }
            } else {
              Box(modifier = cardModifier) {
                Column {
                  for (child in children) {
                    RenderComposeNode(
                      node = child,
                      viewportState = context.viewportState,
                      stateStore = context.stateStore,
                      modifier = Modifier,
                      parent = node,
                      layoutCache = context.layoutCache,
                      navigationListener = context.navigationListener,
                    )
                  }
                  RenderAndroidDialogSemanticActions(
                    node = node,
                    vp = vp,
                    context = context,
                    requestClose = requestClose,
                  )
                }
              }
            }
          }
        }
      }
    }
  }
  register("DIALOG", dialogBuilder)

  register("DRAWER") { node, _, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val visibleAst = node.typedStateBindings["visibleKey"] ?: node.typedStateBindings["visible"]
    val boundKey =
      if (visibleAst != null && visibleAst.hasStateKey()) visibleAst.stateKey else null
    // A literal `open`, or one the core evaluated from an expression (`open={a && b}`), puts the
    // value on the visible key instead of a state key's name.
    val literalVisible = boundKey == null && node.visibleKeyIsLiteral(vp)
    val keyIsValue = literalVisible || node.visibilityReadsRowScope(vp)
    val stateKey: String? = if (keyIsValue) null else boundKey ?: node.visibleKeyStr(vp)

    // A value-driven drawer closes on dismiss until its value turns false and then true again.
    val valueOpen = keyIsValue && isTruthyVisibility(node.visibleKeyStr(vp))
    val dismissedValueOpen = remember(node.id.ifEmpty { node.handle }) { mutableStateOf(false) }
    SideEffect { if (!valueOpen && dismissedValueOpen.value) dismissedValueOpen.value = false }
    val visibleStr =
      if (keyIsValue) {
        if (valueOpen && !dismissedValueOpen.value) "true" else "false"
      } else if (stateKey != null) {
        context.observeControlState(stateKey).value ?: "false"
      } else {
        "false"
      }
    val dismissCoroutineScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val dismissNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val dismissOnStateChanged =
      if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val dismissAndroidContext = env?.androidContext ?: LocalContext.current
    val dismissEngine = if (env != null) env.engine else LocalEngine.current
    val dismissActivePath = env?.activePath ?: LocalActivePath.current

    val hasDrawerDismissHandlers = hasAndroidOverlayDismissActions(node, vp, context)
    val dismissDrawer: () -> Unit = {
      if (!stateKey.isNullOrEmpty()) {
        context.writeControlState(stateKey, "false")
      } else if (!hasDrawerDismissHandlers && valueOpen) {
        dismissedValueOpen.value = true
      }
      if (hasDrawerDismissHandlers) {
        dispatchAndroidOverlayDismissActions(
          node = node,
          vp = vp,
          context = context,
          coroutineScope = dismissCoroutineScope,
          activeNamespace = dismissNamespace,
          androidContext = dismissAndroidContext,
          onStateChanged = dismissOnStateChanged,
          engine = dismissEngine,
          activePath = dismissActivePath,
        )
      }
    }

    val isOpen = visibleStr == "true"
    val direction = node.drawerDirectionStr(vp)?.trim()?.lowercase() ?: "start"
    // Typed only: `drawer_modal` (`optional bool` presence => unset defaults to true). Web emits
    // `ae-modal` (scrim + backdrop-click-to-close) by default unless explicitly set to false.
    val isModal = node.upb(vp).drawerModalVal(vp)

    val transitionState =
      remember(node.handle) { androidx.compose.animation.core.MutableTransitionState(isOpen) }
    transitionState.targetState = isOpen

    if (isOpen || transitionState.currentState || !transitionState.isIdle) {
      val layoutDirection = androidx.compose.ui.platform.LocalLayoutDirection.current
      val isRtl = layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
      val isVerticalDrawer = direction == "top" || direction == "bottom"
      val slidesFromRight =
        when (direction) {
          "right" -> true
          "left" -> false
          "end" -> !isRtl
          "start" -> isRtl
          else -> isRtl
        }
      val drawerEase = androidx.compose.animation.core.CubicBezierEasing(0.16f, 1f, 0.3f, 1f)
      val enterTransition =
        if (isVerticalDrawer) {
          androidx.compose.animation.slideInVertically(
            animationSpec =
              androidx.compose.animation.core.tween(durationMillis = 250, easing = drawerEase),
            initialOffsetY = { fullH -> if (direction == "bottom") fullH else -fullH },
          )
        } else {
          androidx.compose.animation.slideInHorizontally(
            animationSpec =
              androidx.compose.animation.core.tween(durationMillis = 250, easing = drawerEase),
            initialOffsetX = { fullW -> if (slidesFromRight) fullW else -fullW },
          )
        }
      val exitTransition =
        if (isVerticalDrawer) {
          androidx.compose.animation.slideOutVertically(
            animationSpec =
              androidx.compose.animation.core.tween(durationMillis = 220, easing = drawerEase),
            targetOffsetY = { fullH -> if (direction == "bottom") fullH else -fullH },
          )
        } else {
          androidx.compose.animation.slideOutHorizontally(
            animationSpec =
              androidx.compose.animation.core.tween(durationMillis = 220, easing = drawerEase),
            targetOffsetX = { fullW -> if (slidesFromRight) fullW else -fullW },
          )
        }

      androidx.compose.ui.window.Popup(
        properties =
          androidx.compose.ui.window.PopupProperties(
            focusable = isModal,
            dismissOnBackPress = true,
            dismissOnClickOutside = true,
          ),
        onDismissRequest = dismissDrawer,
      ) {
        CompositionLocalProvider(LocalInUnboundedVerticalScroll provides false) {
          Box(modifier = Modifier.fillMaxSize()) {
            if (isModal) {
              androidx.compose.animation.AnimatedVisibility(
                visibleState = transitionState,
                modifier = Modifier.fillMaxSize(),
                enter =
                  androidx.compose.animation.fadeIn(
                    animationSpec = androidx.compose.animation.core.tween(durationMillis = 220)
                  ),
                exit =
                  androidx.compose.animation.fadeOut(
                    animationSpec = androidx.compose.animation.core.tween(durationMillis = 200)
                  ),
              ) {
                Box(
                  modifier =
                    Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.4f)).clickable(
                      interactionSource =
                        remember {
                          androidx.compose.foundation.interaction.MutableInteractionSource()
                        },
                      indication = null,
                    ) {
                      dismissDrawer()
                    }
                )
              }
            }

            val alignment =
              when (direction) {
                "start" -> Alignment.CenterStart
                "end" -> Alignment.CenterEnd
                "left" -> androidx.compose.ui.AbsoluteAlignment.CenterLeft
                "right" -> androidx.compose.ui.AbsoluteAlignment.CenterRight
                "top" -> Alignment.TopCenter
                "bottom" -> Alignment.BottomCenter
                else -> Alignment.CenterStart
              }

            val children = node.children
            val firstChild = children.firstOrNull()
            val classSelectors = node.classSelectors
            val hasOverlayScrimBg =
              isModal && isOverlayBackdropScrimColor(node.upb(vp), vp, classSelectors)
            val ownDrawerWidthDp = node.widthDp(vp, context.viewportState)
            // `width: 80%` / `height: 50%`: a fraction of the popup's full-screen box. Ignore a
            // `100%` overlay-wrapper width when the `DRAWER` node carries a backdrop scrim fill.
            val ownDrawerWidthFraction =
              node.widthFraction(vp)?.takeIf { !(hasOverlayScrimBg && it == 1f) }
            val drawerDelegatesSizingToFirstChild =
              !isVerticalDrawer && ownDrawerWidthDp == null && ownDrawerWidthFraction == null
            val drawerWidthDp =
              ownDrawerWidthDp
                ?: if (drawerDelegatesSizingToFirstChild) {
                  firstChild?.widthDp(vp, context.viewportState)
                } else {
                  null
                }
            val drawerHeightDp = node.heightDp(vp, context.viewportState)
            val drawerWidthFraction =
              ownDrawerWidthFraction
                ?: if (drawerDelegatesSizingToFirstChild) firstChild?.widthFraction(vp) else null
            val drawerHeightFraction = node.heightFraction(vp)
            val drawerMaxWidthDp =
              node.maxWidthDp(vp, context.viewportState)
                ?: if (drawerDelegatesSizingToFirstChild) {
                  firstChild?.maxWidthDp(vp, context.viewportState)
                } else {
                  null
                }
            val drawerBg =
              resolveAndroidDrawerPanelBackground(
                node = node,
                firstChild = firstChild,
                vp = vp,
                isModal = isModal,
                viewportState = context.viewportState,
                colorScheme = aetherColorScheme,
              )
            val drawerPadding =
              node.paddingInsets(vp, context.viewportState)?.takeIf { !hasOverlayScrimBg }
            val panelSizeModifier =
              if (isVerticalDrawer) {
                when {
                  drawerHeightDp != null -> Modifier.fillMaxWidth().height(drawerHeightDp)
                  drawerHeightFraction != null ->
                    Modifier.fillMaxWidth().fillMaxHeight(drawerHeightFraction.coerceIn(0f, 1f))
                  else -> Modifier.fillMaxWidth()
                }
              } else {
                when {
                  drawerWidthDp != null -> Modifier.width(drawerWidthDp).fillMaxHeight()
                  drawerWidthFraction != null ->
                    Modifier.fillMaxWidth(drawerWidthFraction.coerceIn(0f, 1f)).fillMaxHeight()
                  else -> Modifier.fillMaxHeight()
                }.then(
                  if (drawerMaxWidthDp != null) Modifier.widthIn(max = drawerMaxWidthDp)
                  else Modifier
                )
              }
            val panelPaddingModifier =
              if (drawerPadding != null) Modifier.applyResolvedEdgeInsets(drawerPadding)
              else Modifier

            androidx.compose.animation.AnimatedVisibility(
              visibleState = transitionState,
              modifier = Modifier.align(alignment),
              enter = enterTransition,
              exit = exitTransition,
            ) {
              Box(
                modifier =
                  panelSizeModifier
                    .shadow(8.dp)
                    .background(drawerBg)
                    .clickable(
                      interactionSource =
                        remember {
                          androidx.compose.foundation.interaction.MutableInteractionSource()
                        },
                      indication = null,
                      onClick = {},
                    )
                    .then(panelPaddingModifier)
              ) {
                Column {
                  for (child in children) {
                    RenderComposeNode(
                      node = child,
                      viewportState = context.viewportState,
                      stateStore = context.stateStore,
                      modifier = Modifier,
                      parent = node,
                      layoutCache = context.layoutCache,
                      navigationListener = context.navigationListener,
                    )
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}

/**
 * Executes the navigation described by a node's typed link fields (see [TypedLinkNavigation]).
 *
 * Order matches the browser's own precedence for an anchor: `download` wins over `target`, and both
 * win over the SPA router (`client/web/runtime/src/plugins/spa.ts` skips interception for download
 * links and for `target="_blank"`). The in-app branch is dispatched as the same typed NAVIGATE
 * command that authored actions use (`url` → `NavigateParams.screen_id`, `replaces_history_entry` →
 * `NavigateParams.replace`), so route resolution, security checks, history bookkeeping and
 * `NavigationListener.onNavigate` all behave identically.
 */
internal fun performTypedNavigation(
  nav: TypedLinkNavigation,
  androidContext: android.content.Context,
  stateStore: StateStore,
  scope: CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  viewportState: AetherHostState?,
  currentPath: String,
  telemetry: com.google.aetherux.adapter.TelemetryEvent? = null,
) {
  val hasScheme = nav.url.contains("://")
  if (nav.isDownload) {
    // `download[=filename]`: fetch the bytes into the app-scoped Downloads directory using the
    // same `java.net.URL` path the image loader uses (DownloadManager is flagged by Android
    // Lint and needs no extra capability here). Relative URLs resolve against the same dev
    // host the image loader assumes, which `RuntimeEnv` supplies (and withholds from a
    // release build that has no configured server).
    val absoluteUrl =
      if (hasScheme) nav.url else if (nav.url.startsWith("/")) RuntimeEnv.resolve(nav.url) else null
    if (absoluteUrl == null) {
      Log.w("Cannot download a relative URL without a host")
      return
    }
    val requestedName = nav.downloadFilename?.takeIf { it.isNotEmpty() }
    val fileName =
      (requestedName
          ?: absoluteUrl.substringAfterLast('/').substringBefore('?').ifEmpty { "download" })
        .replace(Regex("[^A-Za-z0-9._-]"), "_")
    scope.launch(Dispatchers.IO) {
      try {
        val dir =
          androidContext.getExternalFilesDir(android.os.Environment.DIRECTORY_DOWNLOADS)
            ?: java.io.File(androidContext.filesDir, "downloads").apply { mkdirs() }
        val target = java.io.File(dir, fileName)
        val bytes = URL(absoluteUrl).readBytes()
        target.writeBytes(bytes)
        Log.v { "Downloaded '${nav.url}' (${bytes.size} bytes) to ${target.absolutePath}" }
      } catch (e: Exception) {
        Log.e("Download failed", e)
      }
    }
    return
  }
  if (nav.opensExternally && hasScheme) {
    // `target="_blank"`: leave the app. Relative URLs have no external meaning on Android and
    // fall through to the in-app router below (web would open the same origin in a new tab).
    // `rel="noopener"` / `"noreferrer"` open it in a context (task) of its own.
    LinkRelations.openExternally(androidContext, nav.url, nav.rel)
    return
  }
  // Same typed command the compiler emits for an authored navigate action, so a typed link
  // gets exactly the enforcement a declarative action gets (scheme blocklist, external-link
  // handoff, privileged-route blocklist, sandbox purge, history-stack bookkeeping) from a
  // single implementation and without a JSON round-trip.
  val navigateCmd =
    ClientCommand(
      type = CommandType.COMMAND_TYPE_NAVIGATE,
      _navigateParams = ClientNavigateParams(screenId = nav.url, replace = nav.replacesHistoryEntry),
    )
  handleProtoCommand(
    cmd = navigateCmd,
    stateStore = stateStore,
    scope = scope,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    namespace = namespace,
    context = androidContext,
    onStateChanged = onStateChanged,
    engine = engine,
    viewportState = viewportState,
    currentPath = currentPath,
    telemetry = telemetry,
  )
}

private fun hasAndroidPrimaryActionSlot(
  node: UpbNode,
  vp: Long,
  viewportState: AetherHostState?,
): Boolean {
  if (!node.componentProp(vp, "primaryActionIcon").isNullOrEmpty()) return true
  if (!node.componentProp(vp, "primaryActionLabel").isNullOrEmpty()) return true
  if (
    node.typedStateBindings.containsKey("primaryActionIcon") ||
      node.typedStateBindings.containsKey("primaryActionLabel")
  ) {
    return true
  }
  return node.findProtoAction(vp, "onPrimaryAction", viewportState = viewportState) != null
}

private fun isAndroidPrimaryDialogButton(node: UpbNode, vp: Long): Boolean {
  val variant = node.variantVal(vp)
  if (
    variant == ComponentVariant.COMPONENT_VARIANT_PRIMARY ||
      variant == ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE
  ) {
    return true
  }
  return node.classSelectors.any { it.contains("primary") || it.contains("confirm") }
}

/**
 * Dispatches a dialog or drawer's `onOpenChange` and `onClose` handlers with
 * `$event = { value: false, open: false }`. Returns `true` when at least one dismiss handler is
 * declared on [node].
 */
/** Whether [node] declares an `onOpenChange` or `onClose` dismiss handler. */
internal fun hasAndroidOverlayDismissActions(
  node: UpbNode,
  vp: Long,
  context: ComposeComponentContext,
): Boolean =
  node.hasActionTrigger(vp, "onOpenChange", viewportState = context.viewportState) ||
    node.hasActionTrigger(vp, "onClose", viewportState = context.viewportState)

internal fun dispatchAndroidOverlayDismissActions(
  node: UpbNode,
  vp: Long,
  context: ComposeComponentContext,
  coroutineScope: CoroutineScope,
  activeNamespace: String = "",
  androidContext: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  activePath: String = "",
): Boolean {
  val event = InteractionEvent(mapOf("value" to false, "open" to false))
  var fired = false
  for (trig in listOf("onOpenChange", "onClose")) {
    val protoAction = node.findProtoAction(vp, trig, viewportState = context.viewportState)
    if (protoAction != null) {
      fired = true
      handleProtoAction(
        action = protoAction,
        stateStore = context.stateStore,
        scope = coroutineScope,
        navigationListener = context.navigationListener,
        layoutCache = context.layoutCache,
        namespace = activeNamespace,
        context = androidContext,
        onStateChanged = onStateChanged,
        engine = engine,
        viewportState = context.viewportState,
        currentPath = activePath,
        actionKey = "${node.id(vp)}:$trig",
        event = event,
      )
    }
  }
  return fired
}

private fun dispatchAndroidNamedTriggers(
  node: UpbNode,
  vp: Long,
  triggers: List<String>,
  context: ComposeComponentContext,
  coroutineScope: CoroutineScope,
  activeNamespace: String,
  androidContext: android.content.Context,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  activePath: String,
) {
  for (trig in triggers) {
    val protoAction = node.findProtoAction(vp, trig, viewportState = context.viewportState)
    if (protoAction != null) {
      handleProtoAction(
        action = protoAction,
        stateStore = context.stateStore,
        scope = coroutineScope,
        navigationListener = context.navigationListener,
        layoutCache = context.layoutCache,
        namespace = activeNamespace,
        context = androidContext,
        onStateChanged = onStateChanged,
        engine = engine,
        viewportState = context.viewportState,
        currentPath = activePath,
        actionKey = "${node.id(vp)}:$trig",
      )
      return
    }
  }
}

@Composable
private fun RenderAndroidPrimaryActionFab(
  node: UpbNode,
  vp: Long,
  context: ComposeComponentContext,
) {
  val env = context.leanEnv
  val coroutineScope =
    env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = if (env != null) env.engine else LocalEngine.current
  val activePath = env?.activePath ?: LocalActivePath.current

  val iconBoundKey = node.typedStateBindings["primaryActionIcon"]?.stateKey
  val iconBoundVal =
    if (!iconBoundKey.isNullOrEmpty()) context.observeControlState(iconBoundKey).value ?: "" else ""
  val rawIcon = iconBoundVal.ifEmpty { node.componentProp(vp, "primaryActionIcon") ?: "" }

  val labelBoundKey = node.typedStateBindings["primaryActionLabel"]?.stateKey
  val labelBoundVal =
    if (!labelBoundKey.isNullOrEmpty()) context.observeControlState(labelBoundKey).value ?: ""
    else ""
  val label = labelBoundVal.ifEmpty { node.componentProp(vp, "primaryActionLabel") ?: "" }

  val resolvedIcon = SemanticIcons.resolveIconName(rawIcon)
  val svgPathData =
    if (resolvedIcon.isNotEmpty()) SemanticIcons.resolveSvgPath(resolvedIcon) else null
  val a11yDescription = label.ifEmpty { resolvedIcon.ifEmpty { "Primary action" } }

  FloatingActionButton(
    onClick = {
      dispatchAndroidNamedTriggers(
        node = node,
        vp = vp,
        triggers = listOf("onPrimaryAction"),
        context = context,
        coroutineScope = coroutineScope,
        activeNamespace = activeNamespace,
        androidContext = androidContext,
        onStateChanged = onStateChanged,
        engine = engine,
        activePath = activePath,
      )
    },
    shape = RoundedCornerShape(16.dp),
    modifier =
      Modifier.testTag("aether_primary_action_fab").semantics {
        contentDescription = a11yDescription
      },
  ) {
    Row(
      modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
      if (svgPathData != null) {
        val vectorPath = remember(svgPathData) { getOrParseSvgPath(svgPathData) }
        val fgColor = LocalContentColor.current
        Canvas(modifier = Modifier.size(24.dp)) {
          val scaleX = size.width / 24f
          val scaleY = size.height / 24f
          withTransform({ scale(scaleX, scaleY, pivot = Offset.Zero) }) {
            drawPath(path = vectorPath, color = fgColor)
          }
        }
      } else if (resolvedIcon.isNotEmpty()) {
        Text(text = resolvedIcon)
      }
      if (label.isNotEmpty()) {
        Text(text = label, fontWeight = FontWeight.SemiBold)
      }
    }
  }
}

/**
 * Returns true when [node]'s authored `background_color` represents a modal backdrop scrim (e.g.,
 * `.ae-dialog-overlay` / `.ae-drawer` `var(--color-surface-overlay)` or a translucent dark scrim)
 * rather than an opaque panel or card surface. Mirrors iOS `isOverlayBackdropScrimColor`.
 */
internal fun isOverlayBackdropScrimColor(
  node: UpbNode,
  vp: Long,
  classSelectors: List<String> = emptyList(),
): Boolean {
  if (!node.isValid) return false
  if (node.hasLayoutStyleBackgroundColorTokenKey(vp)) {
    val key = node.layoutStyleBackgroundColorTokenKey(vp).lowercase()
    if (key.contains("surface-overlay") || key.contains("scrim") || key.contains("backdrop")) {
      return true
    }
  }
  if (node.hasLayoutStyleBackgroundColorArgb(vp)) {
    val argb = node.layoutStyleBackgroundColorArgb(vp)
    val alpha = (argb ushr 24) and 0xFF
    if (alpha in 1..0xEB) {
      val hasOverlayClass = classSelectors.any {
        it == "ae-drawer" ||
          it == "ae-drawer-overlay" ||
          it == "ae-dialog-overlay" ||
          it == "ae-doc-drawer" ||
          it == "ae-doc-search-modal"
      }
      if (hasOverlayClass) return true
      val r = (argb ushr 16) and 0xFF
      val g = (argb ushr 8) and 0xFF
      val b = argb and 0xFF
      if (r <= 0x20 && g <= 0x28 && b <= 0x38) return true
    }
  }
  return false
}

/**
 * Resolves the outer card surface color for a `NODE_TYPE_DIALOG`, returning `null` when a single
 * styled child (such as `.ae-dialog-card` or `.ae-doc-search-card`) already provides its own card
 * surface and no semantic action bar is appended.
 */
internal fun resolveAndroidDialogCardSurface(
  node: UpbNode,
  singleChild: UpbNode?,
  vp: Long,
  isModal: Boolean,
  hasSemanticActions: Boolean,
  viewportState: AetherHostState?,
  colorScheme: ColorScheme,
): Color? {
  val classSelectors = node.classSelectors
  val hasOverlayScrimBg = isModal && isOverlayBackdropScrimColor(node.upb(vp), vp, classSelectors)
  val ownDialogBg =
    node.backgroundColorVal(vp, viewportState, colorScheme)?.takeIf {
      it.alpha > 0f && !hasOverlayScrimBg
    }
  val hasOwnDialogTokenBg = node.hasLayoutStyleBackgroundColorTokenKey(vp) && !hasOverlayScrimBg
  val childHasCardSurface =
    singleChild != null &&
      ((singleChild.backgroundColorVal(vp, viewportState, colorScheme)?.alpha ?: 0f) > 0f ||
        (singleChild.hasLayoutStyleBackgroundColorTokenKey(vp) &&
          !isOverlayBackdropScrimColor(singleChild.upb(vp), vp, singleChild.classSelectors)))
  if (!hasSemanticActions && ownDialogBg == null && !hasOwnDialogTokenBg && childHasCardSurface) {
    return null
  }
  return ownDialogBg
    ?: if (isModal) colorScheme.surface else colorScheme.surface.copy(alpha = 0.98f)
}

/**
 * Resolves the panel surface color for a `NODE_TYPE_DRAWER`, ignoring modal backdrop scrim fills
 * (such as `.ae-drawer`'s `--color-surface-overlay`) in favor of the panel child's background or
 * [colorScheme.surface].
 */
internal fun resolveAndroidDrawerPanelBackground(
  node: UpbNode,
  firstChild: UpbNode?,
  vp: Long,
  isModal: Boolean,
  viewportState: AetherHostState?,
  colorScheme: ColorScheme,
): Color {
  val hasOverlayScrimBg =
    isModal && isOverlayBackdropScrimColor(node.upb(vp), vp, node.classSelectors)
  val ownDrawerBg =
    node.backgroundColorVal(vp, viewportState, colorScheme)?.takeIf {
      it.alpha > 0f && !hasOverlayScrimBg
    }
  return ownDrawerBg
    ?: firstChild?.backgroundColorVal(vp, viewportState, colorScheme)?.takeIf { it.alpha > 0f }
    ?: colorScheme.surface
}

private fun hasAndroidDialogSemanticActions(
  node: UpbNode,
  vp: Long,
  context: ComposeComponentContext,
): Boolean {
  val confirmBoundKey =
    node.typedStateBindings["confirmText"]?.stateKey
      ?: node.typedStateBindings["confirmLabel"]?.stateKey
  if (!confirmBoundKey.isNullOrEmpty()) return true
  val confirmProp =
    node.componentProp(vp, "confirmText") ?: node.componentProp(vp, "confirmLabel") ?: ""
  if (confirmProp.isNotEmpty()) return true

  val dismissBoundKey =
    node.typedStateBindings["dismissText"]?.stateKey
      ?: node.typedStateBindings["cancelText"]?.stateKey
      ?: node.typedStateBindings["cancelLabel"]?.stateKey
  if (!dismissBoundKey.isNullOrEmpty()) return true
  val dismissProp =
    node.componentProp(vp, "dismissText")
      ?: node.componentProp(vp, "cancelText")
      ?: node.componentProp(vp, "cancelLabel")
      ?: ""
  return dismissProp.isNotEmpty()
}

@Composable
private fun RenderAndroidDialogSemanticActions(
  node: UpbNode,
  vp: Long,
  context: ComposeComponentContext,
  requestClose: () -> Unit,
) {
  val confirmBoundKey =
    node.typedStateBindings["confirmText"]?.stateKey
      ?: node.typedStateBindings["confirmLabel"]?.stateKey
  val confirmBoundVal =
    if (!confirmBoundKey.isNullOrEmpty()) context.observeControlState(confirmBoundKey).value ?: ""
    else ""
  val confirmText = confirmBoundVal.ifEmpty {
    node.componentProp(vp, "confirmText") ?: node.componentProp(vp, "confirmLabel") ?: ""
  }

  val dismissBoundKey =
    node.typedStateBindings["dismissText"]?.stateKey
      ?: node.typedStateBindings["cancelText"]?.stateKey
      ?: node.typedStateBindings["cancelLabel"]?.stateKey
  val dismissBoundVal =
    if (!dismissBoundKey.isNullOrEmpty()) context.observeControlState(dismissBoundKey).value ?: ""
    else ""
  val dismissText = dismissBoundVal.ifEmpty {
    node.componentProp(vp, "dismissText")
      ?: node.componentProp(vp, "cancelText")
      ?: node.componentProp(vp, "cancelLabel")
      ?: ""
  }
  if (confirmText.isEmpty() && dismissText.isEmpty()) return

  val env = context.leanEnv
  val coroutineScope =
    env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = if (env != null) env.engine else LocalEngine.current
  val activePath = env?.activePath ?: LocalActivePath.current

  // Material 3 dialog action ordering: right-aligned at bottom-end, with Dismiss to the left of
  // Confirm.
  Row(
    modifier =
      Modifier.fillMaxWidth().padding(top = 8.dp, start = 16.dp, end = 16.dp, bottom = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (dismissText.isNotEmpty()) {
      TextButton(
        onClick = {
          dispatchAndroidNamedTriggers(
            node = node,
            vp = vp,
            triggers = listOf("onCancel", "onDismiss"),
            context = context,
            coroutineScope = coroutineScope,
            activeNamespace = activeNamespace,
            androidContext = androidContext,
            onStateChanged = onStateChanged,
            engine = engine,
            activePath = activePath,
          )
          requestClose()
        }
      ) {
        Text(text = dismissText)
      }
    }
    if (confirmText.isNotEmpty()) {
      TextButton(
        onClick = {
          dispatchAndroidNamedTriggers(
            node = node,
            vp = vp,
            triggers = listOf("onConfirm"),
            context = context,
            coroutineScope = coroutineScope,
            activeNamespace = activeNamespace,
            androidContext = androidContext,
            onStateChanged = onStateChanged,
            engine = engine,
            activePath = activePath,
          )
          requestClose()
        }
      ) {
        Text(text = confirmText, fontWeight = FontWeight.SemiBold)
      }
    }
  }
}

/**
 * Whether this node's `visible` / `visibleKey` binding reads a list row's variables
 * (`StateBinding.reads_row_scope`, set by the core): the core then evaluated it into the node's
 * visible key, which is a value, not a state key.
 */
internal fun UpbNode.visibilityReadsRowScope(vp: Long): Boolean {
  val n = stateBindingsCount(vp)
  for (i in 0 until n) {
    val key = stateBindingsKey(vp, i)
    val isVisibility =
      key == "visibleKey" ||
        key == "visible" ||
        stateBindingsField(vp, i) == BINDING_FIELD_DIALOG_VISIBLE_KEY
    if (isVisibility && stateBindingsReadsRowScope(vp, i)) return true
  }
  return false
}

/** Whether the visible key holds a `"true"`/`"false"` value rather than a state key's name. */
internal fun UpbNode.visibleKeyIsLiteral(vp: Long): Boolean {
  val key = visibleKeyStr(vp)
  return key == "true" || key == "false"
}

/** `StateBinding.field` for `BINDING_FIELD_DIALOG_VISIBLE_KEY` (layout.proto). */
private const val BINDING_FIELD_DIALOG_VISIBLE_KEY = 48

/** A core-evaluated visibility string: anything but empty, `"false"`, `"0"` or `"null"` is open. */
internal fun isTruthyVisibility(value: String?): Boolean =
  !value.isNullOrEmpty() && value.lowercase() !in setOf("false", "0", "null")
