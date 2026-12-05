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

/** Payload delivered to [D3Live]'s `onMarkClick` callback. */
data class D3MarkClickEvent(
  val id: String = "",
  val kind: String = "",
  val label: String = "",
  val tooltip: String = "",
  val datum: String = "",
  val from: String = "",
  val to: String = "",
)

/** Payload delivered to [D3Live]'s `onMarkHover` callback. */
data class D3MarkHoverEvent(
  val id: String = "",
  val kind: String = "",
  val label: String = "",
  val tooltip: String = "",
  val from: String = "",
  val to: String = "",
)

/** Payload delivered to [D3Live]'s `onSelect` callback (`ids` is a JSON array). */
data class D3SelectEvent(val ids: String = "", val primaryId: String = "", val source: String = "")

/** Payload delivered to [D3Live]'s `onZoom` callback. */
data class D3ZoomEvent(val k: Double = 1.0, val x: Double = 0.0, val y: Double = 0.0)

/** Payload delivered to [D3Live]'s `onBrush` callback. */
data class D3BrushEvent(val selection: String = "")

/** Payload delivered to [D3Live]'s `onEmit` callback. */
data class D3EmitEvent(val name: String = "", val payload: String = "")

/** Payload delivered to [D3Live]'s `onError` callback. */
data class D3ErrorEvent(val code: String = "", val message: String = "", val hint: String = "")

/**
 * A D3 v7 data visualization (`native_views/d3-live`). Compiles ahead of time to zero-JS
 * `NodeType::Svg` when static, or runs inside Aether's single Boa runtime + `Ae2dCanvasPlayer` when
 * dynamic or interactive.
 */
@Composable
@AetherNativeView("D3Live")
fun D3Live(
  id: String? = null,
  code: String? = null,
  src: String? = null,
  data: Any? = null,
  state: Any? = null,
  width: Number? = null,
  height: Number? = null,
  theme: String? = null,
  sandbox: String? = null,
  selectedMarks: Any? = null,
  selectable: Boolean? = null,
  multiSelect: Boolean? = null,
  panZoom: Boolean? = null,
  streaming: Boolean? = null,
  onMarkClick: ((D3MarkClickEvent) -> Unit)? = null,
  onEdgeClick: ((D3MarkClickEvent) -> Unit)? = null,
  onMarkHover: ((D3MarkHoverEvent) -> Unit)? = null,
  onSelect: ((D3SelectEvent) -> Unit)? = null,
  onZoom: ((D3ZoomEvent) -> Unit)? = null,
  onBrush: ((D3BrushEvent) -> Unit)? = null,
  onEmit: ((D3EmitEvent) -> Unit)? = null,
  onError: ((D3ErrorEvent) -> Unit)? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
) {}
