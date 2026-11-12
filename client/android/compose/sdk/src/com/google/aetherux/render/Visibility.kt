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

import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** `IntersectionDirection` numbers (layout.proto). */
internal const val INTERSECTION_DIRECTION_INCREASE = 1
internal const val INTERSECTION_DIRECTION_DECREASE = 2

/** The visibility triggers this tracker handles (STATE_SEMANTICS.md §11). */
internal val VISIBILITY_TRACKED_TRIGGERS =
  setOf("onVisible", "onHidden", "onVisibilityChange", "onDwellCancel")

/**
 * The crossing a new visible [ratio] causes, given whether the node is [entered] (mirrors
 * `core/src/visibility.rs::crossing`): +1 enters, -1 leaves, 0 nothing. [exit] is already clamped
 * to at most [enter] ([visibilityExitRatio]).
 */
internal fun visibilityCrossing(entered: Boolean, ratio: Float, enter: Float, exit: Float): Int {
  val r = if (ratio.isNaN()) 0f else ratio.coerceIn(0f, 1f)
  return if (!entered) {
    if (if (enter <= 0f) r > 0f else r >= enter) 1 else 0
  } else {
    if (if (exit <= 0f) r <= 0f else r < exit) -1 else 0
  }
}

/** `intersection_exit_ratio` defaulted to, and clamped to at most, the enter ratio. */
internal fun visibilityExitRatio(enter: Float, exit: Float?): Float {
  val e = if (enter.isNaN()) 0f else enter.coerceIn(0f, 1f)
  val x = exit?.takeUnless { it.isNaN() }?.coerceIn(0f, 1f) ?: e
  return minOf(x, e)
}

/**
 * The fraction of the node's box that is visible in the window: `boundsInWindow` is already clipped
 * by every ancestor layout (scroll viewports included). A zero-area node counts as fully visible
 * while its position is inside the window.
 */
internal fun visibleRatio(coords: LayoutCoordinates): Float {
  if (!coords.isAttached) return 0f
  val w = coords.size.width.toFloat()
  val h = coords.size.height.toFloat()
  val b = coords.boundsInWindow()
  if (w <= 0f || h <= 0f) {
    val root = coords.findRootCoordinates().size
    val pos = b.topLeft
    return if (pos.x >= 0f && pos.y >= 0f && pos.x <= root.width && pos.y <= root.height) 1f else 0f
  }
  val visible = maxOf(0f, b.width) * maxOf(0f, b.height)
  return (visible / (w * h)).coerceIn(0f, 1f)
}

/**
 * Tracks one node's visibility actions: each action keeps its own entered state against its own
 * thresholds and fires per STATE_SEMANTICS.md §11. [fire] dispatches an action with its `$event`.
 */
internal class VisibilityTracker(
  actions: List<ClientAction>,
  private val scope: CoroutineScope,
  /** `"<viewport>:<node id>"`: identifies this node's visibility-group candidate. */
  private val key: String = "",
  private val viewportKey: Int = 0,
  private val fire: (ClientAction, InteractionEvent) -> Unit,
) {
  private class Entry(val action: ClientAction) {
    val enter =
      if (action.intersectionRatio.isNaN()) 0f else action.intersectionRatio.coerceIn(0f, 1f)
    val exit = visibilityExitRatio(action.intersectionRatio, action.intersectionExitRatio)
    var entered = false
    var dwell: Job? = null
  }

  private val entries = actions.filter { it.trigger in VISIBILITY_TRACKED_TRIGGERS }.map(::Entry)
  private var lastRatio = 0f

  // Visibility groups (§15): the node competes in the group of its first onActive / onInactive.
  private val groupActions = actions.filter {
    it.trigger == "onActive" || it.trigger == "onInactive"
  }
  private val groupSpec =
    groupActions.firstOrNull { it.trigger == "onActive" } ?: groupActions.firstOrNull()
  private val groupKey = groupSpec?.let { "$key:${it.visibilityGroup}" }
  private val activeDwells = HashMap<ClientAction, Job>()
  private val member =
    object : VisibilityGroups.Member {
      override fun onActive(ratio: Float) {
        for (a in groupActions) {
          if (a.trigger != "onActive") continue
          if (a.dwellMs > 0) {
            activeDwells.remove(a)?.cancel()
            activeDwells[a] = scope.launch {
              delay(a.dwellMs.toLong())
              activeDwells.remove(a)
              fire(a, groupEvent(a, ratio))
            }
          } else {
            fire(a, groupEvent(a, ratio))
          }
        }
      }

      override fun onInactive(ratio: Float) {
        for (job in activeDwells.values) job.cancel()
        activeDwells.clear()
        for (a in groupActions) if (a.trigger == "onInactive") fire(a, groupEvent(a, ratio))
      }
    }

  private fun groupEvent(a: ClientAction, ratio: Float) =
    InteractionEvent.of("visibleRatio" to ratio.toDouble(), "group" to a.visibilityGroup)

  val isEmpty: Boolean
    get() = entries.isEmpty() && groupActions.isEmpty()

  /** Reports the node's geometry to its visibility group (§15), if it is in one. */
  fun updateGroup(visible: androidx.compose.ui.geometry.Rect, area: Float) {
    val spec = groupSpec ?: return
    val enter = if (spec.intersectionRatio.isNaN()) 0f else spec.intersectionRatio.coerceIn(0f, 1f)
    VisibilityGroups.report(
      GroupCandidate(
        key = groupKey!!,
        viewportKey = viewportKey,
        group = spec.visibilityGroup,
        visible = visible,
        area = area,
        enter = enter,
        exit = visibilityExitRatio(spec.intersectionRatio, spec.intersectionExitRatio),
      ),
      member,
    )
  }

  fun update(ratio: Float) {
    lastRatio = ratio
    for (e in entries) {
      when (visibilityCrossing(e.entered, ratio, e.enter, e.exit)) {
        1 -> {
          e.entered = true
          onCrossing(e, increase = true, ratio)
        }
        -1 -> {
          e.entered = false
          onCrossing(e, increase = false, ratio)
        }
      }
    }
  }

  /** Unmount: not a crossing; pending dwells are cancelled and nothing fires. */
  fun dispose() {
    for (e in entries) {
      e.dwell?.cancel()
      e.dwell = null
    }
    for (job in activeDwells.values) job.cancel()
    activeDwells.clear()
    groupKey?.let { VisibilityGroups.remove(it) }
  }

  private fun event(increase: Boolean, ratio: Float) =
    InteractionEvent.of(
      "visibleRatio" to ratio.toDouble(),
      "direction" to if (increase) "increase" else "decrease",
    )

  private fun onCrossing(e: Entry, increase: Boolean, ratio: Float) {
    val a = e.action
    when (a.trigger) {
      "onVisible",
      "onHidden" -> {
        val defaultDir =
          if (a.trigger == "onVisible") INTERSECTION_DIRECTION_INCREASE
          else INTERSECTION_DIRECTION_DECREASE
        val dir = if (a.intersectionDirection == 0) defaultDir else a.intersectionDirection
        val matches = (dir == INTERSECTION_DIRECTION_INCREASE) == increase
        if (!increase) {
          e.dwell?.cancel()
          e.dwell = null
        }
        if (!matches) return
        if (increase && a.dwellMs > 0 && a.trigger == "onVisible") {
          e.dwell?.cancel()
          e.dwell = scope.launch {
            delay(a.dwellMs.toLong())
            e.dwell = null
            if (e.entered) fire(a, event(true, lastRatio))
          }
        } else {
          fire(a, event(increase, ratio))
        }
      }
      "onVisibilityChange" -> fire(a, event(increase, ratio))
      "onDwellCancel" -> {
        if (a.dwellMs <= 0) return
        if (increase) {
          e.dwell?.cancel()
          e.dwell = scope.launch {
            delay(a.dwellMs.toLong())
            e.dwell = null
          }
        } else if (e.dwell != null) {
          e.dwell?.cancel()
          e.dwell = null
          fire(a, event(false, ratio))
        }
      }
    }
  }
}

/** Feeds [tracker] the node's visible ratio on every layout and scroll change. */
internal fun Modifier.aetherVisibility(tracker: VisibilityTracker): Modifier =
  if (tracker.isEmpty) this
  else
    onGloballyPositioned {
      tracker.update(visibleRatio(it))
      if (it.isAttached) {
        tracker.updateGroup(it.boundsInWindow(), it.size.width.toFloat() * it.size.height)
      }
    }
