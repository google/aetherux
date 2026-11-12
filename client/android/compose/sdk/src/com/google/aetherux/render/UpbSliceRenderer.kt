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

package com.google.aetherux.render

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/**
 * Minimal pure-UPB Compose renderer.
 *
 * This is the vertical slice for the arena migration: a complete path from parsed arena memory to
 * composed Compose nodes that touches **no** intermediate wrapper objects, no attribute map, and no
 * string key lookups. It covers only Box, Stack, Text and Screen, which is enough to prove the
 * architecture end to end before the full registry is ported onto it.
 *
 * Everything here reads through [UpbNode] against the viewport pointer in [LocalViewportHandle].
 * Nothing is materialised: a node is one `Long`, and an unread field costs nothing.
 */

// NodeType values from layout.proto. Mirrored as constants rather than taken
// from the generated proto enum so the renderer does not depend on the Java
// proto runtime just to switch on a tag.
private const val NODE_TYPE_BOX = 0
private const val NODE_TYPE_STACK = 1
private const val NODE_TYPE_TEXT = 2
private const val NODE_TYPE_SCREEN = 8
// Lay out as NODE_TYPE_STACK (`isStackLayout`).
private const val NODE_TYPE_APP_BAR = 36
private const val NODE_TYPE_DIALOG_ACTIONS = 37

/** Padding read straight from `layout_style`, with no string parsing. */
private fun UpbNode.upbPadding(vp: Long): PaddingValues =
  PaddingValues(
    start = layoutStylePaddingLeftDp(vp).dp,
    top = layoutStylePaddingTopDp(vp).dp,
    end = layoutStylePaddingRightDp(vp).dp,
    bottom = layoutStylePaddingBottomDp(vp).dp,
  )

/**
 * Renders [node] and its subtree directly from arena memory.
 *
 * Unknown node types render their children rather than nothing, so an unported type degrades to a
 * layout hole instead of silently dropping a whole branch during the migration.
 */
@Composable
fun RenderUpbNode(node: UpbNode, modifier: Modifier = Modifier) {
  val vp = LocalViewportHandle.current

  // A handle from a previous generation must not be dereferenced. This is the
  // arena's safety boundary surfacing in the renderer.
  if (vp == 0L || !node.resolves(vp)) return

  val layoutModifier = modifier.padding(node.upbPadding(vp))

  when (node.type(vp)) {
    NODE_TYPE_TEXT -> Text(text = node.textValue(vp), modifier = layoutModifier)

    NODE_TYPE_STACK,
    NODE_TYPE_APP_BAR,
    NODE_TYPE_DIALOG_ACTIONS -> {
      val gap = node.layoutStyleGapDp(vp).dp
      // `direction` is a typed `StackDirection` enum with exactly one
      // spelling per axis; there is deliberately no "horizontal"/"row" alias
      // chain.
      if (node.layoutStyleDirection(vp) == StackDirection.STACK_DIRECTION_HORIZONTAL_VALUE) {
        Row(modifier = layoutModifier, horizontalArrangement = Arrangement.spacedBy(gap)) {
          node.forEachChild(vp) { RenderUpbNode(it) }
        }
      } else {
        Column(modifier = layoutModifier, verticalArrangement = Arrangement.spacedBy(gap)) {
          node.forEachChild(vp) { RenderUpbNode(it) }
        }
      }
    }

    NODE_TYPE_BOX,
    NODE_TYPE_SCREEN -> {
      Box(modifier = layoutModifier) { node.forEachChild(vp) { RenderUpbNode(it) } }
    }

    else -> node.forEachChild(vp) { RenderUpbNode(it) }
  }
}

/**
 * Renders the whole tree currently published on [viewportState].
 *
 * Provides the viewport pointer to the composition, which is what every [UpbNode] read below
 * resolves against.
 */
@Composable
fun RenderUpbTree(viewportState: UiViewportState, modifier: Modifier = Modifier) {
  val vp = viewportState.getRawHandleOrZero()
  androidx.compose.runtime.CompositionLocalProvider(LocalViewportHandle provides vp) {
    val root = upbRoot(vp)
    if (root.isValid) {
      RenderUpbNode(root, modifier)
    }
  }
}
