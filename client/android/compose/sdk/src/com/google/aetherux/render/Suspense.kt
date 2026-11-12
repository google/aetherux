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

@file:Suppress("PackageName")

package com.google.aetherux.render

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.ParentDataModifierNode
import androidx.compose.ui.unit.Density

/**
 * State-store key listing the ids of the `SUSPENSE`s whose content is pending, separated by
 * whitespace (`conformance/STATE_SEMANTICS.md` "Suspense pending state", `core/layout_solver/
 * README.md` §7 rule 4d). A pending `SUSPENSE` shows its `FALLBACK`; its content stays mounted,
 * hidden, so the suspension sources under it keep loading.
 */
internal const val SUSPENSE_PENDING_KEY = "sys.suspense_pending"

/**
 * State-store key holding the registered suspension sources, as whitespace-separated
 * `<suspenseId>|<sourceId>` tokens. [SUSPENSE_PENDING_KEY] is derived from it.
 */
internal const val SUSPENSE_SOURCES_KEY = "sys.suspense_sources"

/**
 * State-store key naming the kinds of suspension source this client loads, written before each
 * layout apply. The core seeds a `<suspenseId>|seed` token for every `SUSPENSE` whose content holds
 * one, so it is pending from the layout's first frame (STATE_SEMANTICS.md §27 rule 5).
 */
internal const val SUSPENSE_LOADERS_KEY = "sys.suspense_loaders"

/** The kinds of suspension source the Compose client loads: lazy views and MCP App embeds. */
internal const val SUSPENSE_LOADERS = "lazy_view mcp_app"

/** The source id of a core-seeded token (`<suspenseId>|seed:<owner>`). */
internal const val SUSPENSE_SEED_SOURCE = "seed"

/**
 * State-store key naming the viewport a layout is about to be applied to: the core tags that
 * apply's seeds `seed:<owner>`, so each viewport drops only its own (a lazy view's sub-viewport
 * shares its owner's store). Written with the apply under [SuspenseSeedApplyLock].
 */
internal const val SUSPENSE_SEED_OWNER_KEY = "sys.suspense_seed_owner"

/** Serializes "name the owner, apply the layout" across threads (lazy views apply off-main). */
internal object SuspenseSeedApplyLock

/** Whether source id [source] is a core seed, of [owner] when given. */
private fun isSeedSource(source: String, owner: String? = null): Boolean =
  if (owner == null) source == SUSPENSE_SEED_SOURCE || source.startsWith("$SUSPENSE_SEED_SOURCE:")
  else source == SUSPENSE_SEED_SOURCE || source == "$SUSPENSE_SEED_SOURCE:$owner"

/** Whether the [SUSPENSE_PENDING_KEY] value [pending] lists suspense [id]. */
internal fun isPendingSuspense(pending: String?, id: String?): Boolean =
  !id.isNullOrEmpty() && pending != null && pending.split(SUSPENSE_WS).any { it == id }

private val SUSPENSE_WS = Regex("\\s+")

/**
 * The id of the `SUSPENSE` a suspension source at [node] suspends in viewport [vp]: the nearest
 * `SUSPENSE` ancestor that has a `FALLBACK` child, skipping one whose `FALLBACK` holds [node] (a
 * fallback's own loads never hold its suspense back). Null when there is none, or it has no id.
 */
internal fun nearestSuspenseId(vp: Long, node: UpbNode): String? {
  var prev = node
  var parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, node.handle))
  var depth = 0
  while (parent.isValid && depth++ < SUSPENSE_MAX_DEPTH) {
    if (parent.nodeTypeVal(vp) == ClientNodeType.SUSPENSE) {
      val viaFallback = prev.nodeTypeVal(vp) == ClientNodeType.FALLBACK
      var hasFallback = false
      parent.forEachChild(vp) {
        if (it.nodeTypeVal(vp) == ClientNodeType.FALLBACK) hasFallback = true
      }
      if (!viaFallback && hasFallback) return parent.id(vp).takeIf { it.isNotEmpty() }
    }
    prev = parent
    parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, parent.handle))
  }
  return null
}

/**
 * The source tokens after [sourceId] suspends [suspenseId] (`suspend`) or settles everywhere
 * (`suspenseId == null`), from the current [SUSPENSE_SOURCES_KEY] value. Pure, for tests.
 */
internal fun nextSuspenseSources(
  current: String?,
  suspenseId: String?,
  sourceId: String,
): List<String> {
  val tokens = current.orEmpty().split(SUSPENSE_WS).filter { it.isNotEmpty() }
  if (suspenseId == null) return tokens.filter { it.substringAfter('|') != sourceId }
  // The first real source of a suspense replaces its seed (whichever viewport seeded it).
  val token = "$suspenseId|$sourceId"
  val kept = tokens.filter {
    it.substringBefore('|') != suspenseId || !isSeedSource(it.substringAfter('|'))
  }
  return if (token in kept) kept else kept + token
}

/** The source tokens of [current] without [owner]'s seeds. Pure, for tests. */
internal fun unseededSuspenseSources(current: String?, owner: String): List<String> =
  current.orEmpty().split(SUSPENSE_WS).filter {
    it.isNotEmpty() && !isSeedSource(it.substringAfter('|'), owner)
  }

/**
 * Drops viewport [owner]'s seeds no source claimed (STATE_SEMANTICS.md §27 rule 5): a `SUSPENSE`
 * whose content held a source that did not mount reveals. Another viewport's seeds are left alone.
 * Call on the main thread, after the viewport's layout's first frames.
 */
internal fun settleSuspenseSeeds(stateStore: StateStore, owner: String) {
  val current = stateStore.getState(SUSPENSE_SOURCES_KEY)
  if (current.isNullOrEmpty() || !current.contains("|$SUSPENSE_SEED_SOURCE")) return
  val kept = unseededSuspenseSources(current, owner)
  if (kept.size != current.split(SUSPENSE_WS).count { it.isNotEmpty() }) {
    writeSuspenseSources(stateStore, kept)
  }
}

/** The [SUSPENSE_PENDING_KEY] value derived from source [tokens]: their suspense ids, once each. */
internal fun pendingSuspenseIds(tokens: List<String>): String =
  tokens.map { it.substringBefore('|') }.distinct().joinToString(" ")

/**
 * Registers [sourceId] as pending under suspense [suspenseId]. Call on the main thread when a
 * source (a lazy view's first load, an MCP App's first resolution) starts loading.
 */
internal fun suspendSuspense(stateStore: StateStore, suspenseId: String, sourceId: String) {
  if (!isSuspenseToken(suspenseId) || !isSuspenseToken(sourceId)) return
  writeSuspenseSources(
    stateStore,
    nextSuspenseSources(stateStore.getState(SUSPENSE_SOURCES_KEY), suspenseId, sourceId),
  )
}

/** Settles [sourceId] (loaded, failed, or gone). Call on the main thread. */
internal fun settleSuspense(stateStore: StateStore, sourceId: String) {
  val current = stateStore.getState(SUSPENSE_SOURCES_KEY)
  if (current.isNullOrEmpty()) return
  writeSuspenseSources(stateStore, nextSuspenseSources(current, null, sourceId))
}

private fun isSuspenseToken(s: String): Boolean =
  s.isNotEmpty() && s.none { it.isWhitespace() || it == '|' }

private fun writeSuspenseSources(stateStore: StateStore, tokens: List<String>) {
  val sources = tokens.joinToString(" ")
  if (sources != stateStore.getState(SUSPENSE_SOURCES_KEY).orEmpty()) {
    stateStore.setState(SUSPENSE_SOURCES_KEY, sources)
  }
  val pending = pendingSuspenseIds(tokens)
  if (pending != stateStore.getState(SUSPENSE_PENDING_KEY).orEmpty()) {
    stateStore.setState(SUSPENSE_PENDING_KEY, pending)
  }
}

private const val SUSPENSE_MAX_DEPTH = 256

/**
 * Parent data of a pending `SUSPENSE`'s content child: [FlexMeasurePolicy] (and [SuspenseBox])
 * neither measure nor place it while [hidden], so it lays out no box and draws nothing, but stays
 * composed (its loads continue). The element is always present on a `SUSPENSE`'s content children,
 * so revealing them only flips [hidden] and keeps their state.
 */
internal data class SuspenseContentElement(val hidden: Boolean) :
  ModifierNodeElement<SuspenseContentNode>() {
  override fun create(): SuspenseContentNode = SuspenseContentNode(hidden)

  override fun update(node: SuspenseContentNode) {
    node.hidden = hidden
  }
}

internal class SuspenseContentNode(var hidden: Boolean) : Modifier.Node(), ParentDataModifierNode {
  override fun Density.modifyParentData(parentData: Any?): Any? =
    if (!hidden) parentData else SuspenseHiddenItem
}

/** Parent data of a hidden pending-suspense content child (see [SuspenseContentElement]). */
internal object SuspenseHiddenItem

/** Whether a measurable's [parentData] marks it hidden pending-suspense content. */
internal fun isSuspenseHidden(parentData: Any?): Boolean = parentData === SuspenseHiddenItem

/** Prepends the suspense content marker to [modifier] (applied last, so it wins). */
internal fun suspenseContentModifier(hidden: Boolean, modifier: Modifier): Modifier =
  SuspenseContentElement(hidden).then(modifier)

/**
 * A `Box` (children stacked at the top start, sized to the largest) that neither measures nor
 * places hidden pending-suspense content: the `SUSPENSE` builder under a non-stack parent.
 */
@Composable
internal fun SuspenseBox(modifier: Modifier, content: @Composable () -> Unit) {
  Layout(content = content, modifier = modifier) { measurables, constraints ->
    val loose = constraints.copy(minWidth = 0, minHeight = 0)
    val placeables = withoutSuspenseHidden(measurables).map { it.measure(loose) }
    val width =
      (placeables.maxOfOrNull { it.width } ?: 0).coerceIn(
        constraints.minWidth,
        constraints.maxWidth,
      )
    val height =
      (placeables.maxOfOrNull { it.height } ?: 0).coerceIn(
        constraints.minHeight,
        constraints.maxHeight,
      )
    layout(width, height) { placeables.forEach { it.place(0, 0) } }
  }
}
