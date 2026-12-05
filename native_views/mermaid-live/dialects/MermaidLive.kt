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

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** Payload delivered to [MermaidLive]'s `onNodeClick` callback. */
data class MermaidNodeClickEvent(
  val id: String = "",
  val kind: String = "",
  val label: String = "",
  val callback: String = "",
  val tooltip: String = "",
)

/** Payload delivered to [MermaidLive]'s `onEdgeClick` callback. */
data class MermaidEdgeClickEvent(
  /** The id the author gave the edge (`e1` in `A e1@--> B`), else `edge-N`. */
  val id: String = "",
  val kind: String = "edge",
  val label: String = "",
  /** The source node's id (`[*]` for a state diagram's start or end). */
  val from: String = "",
  /** The target node's id. */
  val to: String = "",
)

/** Payload delivered to [MermaidLive]'s `onRender` callback. */
data class MermaidRenderEvent(val width: Double = 0.0, val height: Double = 0.0)

/** Payload delivered to [MermaidLive]'s `onError` callback. */
data class MermaidErrorEvent(
  val code: String = "",
  val line: Int = 1,
  val message: String = "",
  val suggestedFix: String = "",
)

/**
 * A Mermaid diagram (`native_views/mermaid-live`). [onNodeClick] gets nodes (and subgraphs,
 * participants, states, classes, entities, slices, bars, points); edges, transitions and
 * relationships are clickable only with [onEdgeClick], and nodes win where they overlap.
 */
@Composable
@AetherNativeView("MermaidLive")
fun MermaidLive(
  id: String? = null,
  code: String? = null,
  src: String? = null,
  theme: String? = null,
  editable: Boolean? = null,
  streaming: Boolean? = null,
  panZoom: Boolean? = null,
  showSource: Boolean? = null,
  rtl: Boolean? = null,
  onNodeClick: ((MermaidNodeClickEvent) -> Unit)? = null,
  onEdgeClick: ((MermaidEdgeClickEvent) -> Unit)? = null,
  onRender: ((MermaidRenderEvent) -> Unit)? = null,
  onError: ((MermaidErrorEvent) -> Unit)? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
) {}
