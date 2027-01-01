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

/** Payload delivered to [SpatialPanel]'s `onMount` callback. */
data class SpatialPanelMountEvent(val mode: String = "", val panelId: String = "")

/** Payload delivered to [SpatialPanel]'s `onUnmount` callback. */
data class SpatialPanelUnmountEvent(val panelId: String = "")

/** Payload delivered to [SpatialPanel]'s `onDismiss` callback. */
data class SpatialPanelDismissEvent(val panelId: String = "")

/** Payload delivered to [SpatialPanel]'s `onMove` callback. */
data class SpatialPanelMoveEvent(
  val x: Double = 0.0,
  val y: Double = 0.0,
  val z: Double = 0.0,
)

/**
 * Container native view (Contract 4) projecting Aether UI children into 3D space
 * with automatic 2D progressive fallback (`native_views/spatial-panel`).
 */
@Composable
@AetherNativeView("SpatialPanel")
fun SpatialPanel(
  id: String? = null,
  target: String = "",
  anchor: String = "head",
  distance: Double = 1.2,
  offset: String = "0 0 0",
  position: String = "0 1.4 -0.8",
  rotation: String = "0 0 0",
  node: String = "",
  slot: String = "",
  widthMeters: Double = 0.48,
  maxHeightMeters: Double = 0.6,
  billboard: String = "y",
  movable: Boolean = false,
  dpi: Int = 1000,
  fallbackMode: String = "bottom-sheet",
  open: Boolean = true,
  title: String = "",
  onMount: ((SpatialPanelMountEvent) -> Unit)? = null,
  onUnmount: ((SpatialPanelUnmountEvent) -> Unit)? = null,
  onDismiss: ((SpatialPanelDismissEvent) -> Unit)? = null,
  onMove: ((SpatialPanelMoveEvent) -> Unit)? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
  content: @Composable () -> Unit = {},
) {}
