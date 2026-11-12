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

import android.os.Handler
import android.os.Looper
import androidx.compose.ui.geometry.Rect

/**
 * One candidate of a visibility group (STATE_SEMANTICS.md §15), as the election sees it.
 *
 * @property visible the visible part of the node's box, in window pixels.
 * @property area the area of the node's whole box.
 */
class GroupCandidate(
  val key: String,
  val viewportKey: Int,
  val group: String,
  val visible: Rect,
  val area: Float,
  val enter: Float,
  val exit: Float,
) {
  /** The visible rect with everything above [occlusionTop] clipped off. */
  fun effectiveRect(occlusionTop: Float): Rect =
    Rect(visible.left, maxOf(visible.top, occlusionTop), visible.right, visible.bottom)

  /** The visible ratio after the occlusion clip. */
  fun effectiveRatio(occlusionTop: Float): Float {
    val r = effectiveRect(occlusionTop)
    if (area <= 0f) return if (r.bottom >= r.top && r.right >= r.left) 1f else 0f
    return (maxOf(0f, r.width) * maxOf(0f, r.height) / area).coerceIn(0f, 1f)
  }
}

/** Whether `a` is more prominent than `b` in a group. */
fun interface GroupComparator {
  fun moreProminent(a: GroupCandidate, b: GroupCandidate, occlusionTop: Float): Boolean
}

/**
 * The process-wide visibility domain (STATE_SEMANTICS.md §15): groups span every Aether viewport.
 * Mirrors `core/src/visibility.rs` (`elect`, `more_prominent`). Elections are coalesced to one per
 * frame on the main thread.
 *
 * Host controls: [setOcclusion], [setGroupEnabled], [setComparator], [activeNode].
 */
object VisibilityGroups {
  /** Occlusion edges; only [EDGE_TOP] affects the election today. */
  const val EDGE_TOP = 0

  internal interface Member {
    fun onActive(ratio: Float)

    fun onInactive(ratio: Float)
  }

  private class Entry(var candidate: GroupCandidate, val member: Member)

  private val entries = LinkedHashMap<String, Entry>()
  private val active = HashMap<String, String>()
  private val disabled = HashSet<String>()
  private val comparators = HashMap<String, GroupComparator>()
  private val occlusions = HashMap<String, Float>()
  private var electionPosted = false
  private val handler by lazy { Handler(Looper.getMainLooper()) }

  /** Whether layouts are right-to-left (ties go to the rightmost candidate). */
  @Volatile var isRtl: Boolean = false

  private val occlusionTop: Float
    get() = occlusions.values.maxOrNull() ?: 0f

  /** Declares host chrome covering [edge] by [px] window pixels; `px <= 0` removes [id]. */
  @JvmStatic
  @Synchronized
  fun setOcclusion(edge: Int, px: Float, id: String) {
    if (edge != EDGE_TOP) return
    if (px <= 0f) occlusions.remove(id) else occlusions[id] = px
    scheduleElection()
  }

  /**
   * A disabled group still elects but dispatches nothing (for example while autoplay is off);
   * re-enabling it dispatches `onActive` for the current winner straight away.
   */
  @JvmStatic
  @Synchronized
  fun setGroupEnabled(group: String, enabled: Boolean) {
    if (enabled) {
      if (disabled.remove(group)) {
        active[group]?.let { key -> entries[key]?.let { fireActive(it) } }
      }
    } else {
      disabled.add(group)
    }
  }

  /** A custom election rule for [group]; null restores the default (topmost, then leading). */
  @JvmStatic
  @Synchronized
  fun setComparator(group: String, comparator: GroupComparator?) {
    if (comparator == null) comparators.remove(group) else comparators[group] = comparator
    scheduleElection()
  }

  /** The key of [group]'s active candidate, or null. */
  @JvmStatic @Synchronized fun activeNode(group: String): String? = active[group]

  @Synchronized
  internal fun report(candidate: GroupCandidate, member: Member) {
    val e = entries[candidate.key]
    if (e == null) entries[candidate.key] = Entry(candidate, member) else e.candidate = candidate
    scheduleElection()
  }

  /** The node unmounted: it leaves the group, firing `onInactive` if it was active. */
  @Synchronized
  internal fun remove(key: String) {
    val e = entries.remove(key) ?: return
    val group = e.candidate.group
    if (active[group] == key) {
      active.remove(group)
      if (group !in disabled) e.member.onInactive(0f)
      scheduleElection()
    }
  }

  /** The whole viewport was torn down: its candidates leave without events. */
  @JvmStatic
  @Synchronized
  fun removeViewport(viewportKey: Int) {
    val gone =
      entries.values.filter { it.candidate.viewportKey == viewportKey }.map { it.candidate }
    for (c in gone) {
      entries.remove(c.key)
      if (active[c.group] == c.key) active.remove(c.group)
    }
    if (gone.isNotEmpty()) scheduleElection()
  }

  /** Test hook: drops every candidate and setting. */
  @Synchronized
  internal fun reset() {
    entries.clear()
    active.clear()
    disabled.clear()
    comparators.clear()
    occlusions.clear()
  }

  private fun scheduleElection() {
    if (electionPosted) return
    electionPosted = true
    handler.post {
      synchronized(this) {
        electionPosted = false
        electAll()
      }
    }
  }

  private fun defaultMoreProminent(
    a: GroupCandidate,
    b: GroupCandidate,
    occlusionTop: Float,
  ): Boolean {
    val ra = a.effectiveRect(occlusionTop)
    val rb = b.effectiveRect(occlusionTop)
    if (ra.top != rb.top) return ra.top < rb.top
    return if (isRtl) ra.right > rb.right else ra.left < rb.left
  }

  /** Runs every group's election now (normally once per frame). */
  @Synchronized
  internal fun electAll() {
    val occ = occlusionTop
    val byGroup = entries.values.groupBy { it.candidate.group }
    for (group in (byGroup.keys + active.keys).toSet()) {
      val members = byGroup[group].orEmpty()
      val cmp = comparators[group]
      fun more(a: GroupCandidate, b: GroupCandidate) =
        cmp?.moreProminent(a, b, occ) ?: defaultMoreProminent(a, b, occ)
      fun eligible(c: GroupCandidate): Boolean {
        val r = c.effectiveRatio(occ)
        return if (c.enter <= 0f) r > 0f else r >= c.enter
      }
      var best: Entry? = null
      for (m in members) {
        if (!eligible(m.candidate)) continue
        if (best == null || more(m.candidate, best.candidate)) best = m
      }
      val curKey = active[group]
      val cur = curKey?.let { entries[it] }
      if (cur != null) {
        val r = cur.candidate.effectiveRatio(occ)
        val exits = if (cur.candidate.exit <= 0f) r <= 0f else r < cur.candidate.exit
        val shifts = !exits && best != null && best !== cur && more(best.candidate, cur.candidate)
        if (!exits && !shifts) continue
        active.remove(group)
        if (group !in disabled) cur.member.onInactive(r)
      } else if (curKey != null) {
        active.remove(group)
      }
      if (best != null) {
        active[group] = best.candidate.key
        if (group !in disabled) fireActive(best)
      }
    }
  }

  private fun fireActive(e: Entry) {
    e.member.onActive(e.candidate.effectiveRatio(occlusionTop))
  }
}
