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

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/**
 * Standard Android intent entry point for notification tap routing (`STATE_SEMANTICS.md` §25 rule
 * 3).
 *
 * Host activities call [extractInitialRoute] in `onCreate` (when `savedInstanceState == null`) to
 * resolve a cold-start notification tap as the initial route instead of `default_route`, and call
 * [handleIntent] in `onNewIntent` to route warm notification taps onto the active navigation stack.
 */
object Intents {
  /** Intent extra key carrying the `aether` push payload JSON string or nested `Bundle`. */
  const val EXTRA_AETHER_PAYLOAD = "aether"

  private val intentNavigationScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

  /**
   * Extracts a canonical JSON payload (`{"aether": ...}`) from [intent] extras, or `null` when
   * [intent] does not carry an Aether push notification payload.
   *
   * Supports both PendingIntents created by `aether_push_fcm` (`EXTRA_AETHER_PAYLOAD` holding the
   * full envelope JSON or inner `aether` JSON object) and system-delivered FCM background
   * notification intents (whose `data` keys arrive as top-level `Intent` string extras alongside
   * `"aether"`).
   */
  @JvmStatic
  fun extractPayloadJson(intent: Intent?): String? {
    val extras = intent?.extras ?: return null
    val raw = extras.get(EXTRA_AETHER_PAYLOAD) ?: return null
    val inner: Map<String, Any?> =
      when (raw) {
        is String -> {
          val trimmed = raw.trim()
          if (trimmed.isEmpty()) return null
          // Full envelope JSON (`{"aether": ...}`) vs inner `aether` JSON (`{"route": ...}`).
          val parsedObj = Json.parseObject(trimmed) ?: return null
          if (parsedObj.containsKey("aether")) return trimmed
          parsedObj
        }
        is Bundle -> bundleToMap(raw)
        else -> return null
      }
    val envelope = LinkedHashMap<String, Any?>()
    envelope["aether"] = inner
    extras.getString("title")?.takeIf { it.isNotEmpty() }?.let { envelope["title"] = it }
    extras.getString("body")?.takeIf { it.isNotEmpty() }?.let { envelope["body"] = it }
    return Json.stringify(envelope)
  }

  /**
   * Evaluates [intent] as a cold-start notification tap against [policy]'s `appRoutes` and
   * [stateStore]'s tap-deduplication history (`STATE_SEMANTICS.md` §25 rule 3).
   *
   * Returns the validated canonical route (including query string, e.g. `"/watch?v=abc123"`) when
   * `decision == "cold_start"`, or `null` when [intent] is not a notification tap, targets a route
   * outside the app's route table, or duplicates an already-consumed notification `id`.
   */
  @JvmStatic
  @JvmOverloads
  fun extractInitialRoute(
    intent: Intent?,
    stateStore: StateStore,
    policy: NotificationsPolicy = Notifications.policy,
  ): String? {
    if (!policy.enabled) return null
    val payloadJson = extractPayloadJson(intent) ?: return null
    val outcome =
      stateStore.evaluateNotificationTap(
        payloadJson = payloadJson,
        allowedRoutes = policy.appRoutes,
        coldStart = true,
      )
    return if (outcome.decision == "cold_start" && outcome.fullRoute.isNotEmpty()) {
      outcome.fullRoute
    } else {
      null
    }
  }

  /**
   * Evaluates [intent] as a warm notification tap (`onNewIntent`) and navigates the active stack
   * when `decision == "warm_navigate"` (`STATE_SEMANTICS.md` §25 rule 3).
   *
   * Routes through [router] (via [navigateToRoute] when provided or obtainable from
   * [viewportState]) and notifies [navigationListener]. Returns `true` when navigation was
   * triggered, or `false` when ignored (non-notification intent, duplicate `id`, or foreign route).
   */
  @JvmStatic
  @JvmOverloads
  fun handleIntent(
    @Suppress("UNUSED_PARAMETER") activity: Activity?,
    intent: Intent?,
    stateStore: StateStore,
    viewportState: UiViewportState? = null,
    layoutCache: LayoutCache? = null,
    router: Router? = null,
    navigationListener: NavigationListener? = null,
    onStateChanged: (() -> Unit)? = null,
    scope: CoroutineScope = intentNavigationScope,
    policy: NotificationsPolicy = Notifications.policy,
  ): Boolean {
    if (!policy.enabled) return false
    val payloadJson = extractPayloadJson(intent) ?: return false
    val outcome =
      stateStore.evaluateNotificationTap(
        payloadJson = payloadJson,
        allowedRoutes = policy.appRoutes,
        coldStart = false,
      )
    if (outcome.decision != "warm_navigate" || outcome.fullRoute.isEmpty()) {
      return false
    }
    val targetPath = outcome.fullRoute
    stateStore.purgeSandboxState()
    if (
      isKnownInPageRoute(stateStore, targetPath) || isKnownInPageRoute(stateStore, outcome.route)
    ) {
      stateStore.setState("sys.active_route", targetPath)
      onStateChanged?.invoke()
      viewportState?.stateStoreChangedWakeup?.invoke()
      navigationListener?.onNavigate(targetPath, replace = false)
      return true
    }
    val effectiveRouter =
      router
        ?: viewportState?.let { vs ->
          runCatching { vs.getOrCreateEngine(stateStore, layoutCache).getRouter() }.getOrNull()
        }
    if (effectiveRouter != null) {
      val currentRoute = viewportState?.currentRoute.orEmpty()
      navigateToRoute(
        router = effectiveRouter,
        path = targetPath,
        replace = false,
        transition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
        viewportState = viewportState,
        layoutCache = layoutCache,
        scope = scope,
        onStateChanged = {
          onStateChanged?.invoke()
          viewportState?.stateStoreChangedWakeup?.invoke()
        },
        currentRoute = currentRoute,
      )
    }
    navigationListener?.onNavigate(targetPath, replace = false)
    return true
  }

  private fun bundleToMap(bundle: Bundle): Map<String, Any?> {
    val obj = LinkedHashMap<String, Any?>()
    for (key in bundle.keySet()) {
      when (val v = bundle.get(key)) {
        is Bundle -> obj[key] = bundleToMap(v)
        is String -> obj[key] = v
        is Number -> obj[key] = v
        is Boolean -> obj[key] = v
      }
    }
    return obj
  }
}
