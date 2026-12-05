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

/** A native map centered on a coordinate, with an optional marker. */
@Composable
@AetherNativeView("NativeMapView")
fun NativeMapView(
  id: String? = null,
  latitude: Number? = 37.422,
  longitude: Number? = -122.0841,
  zoom: Number? = 14,
  markerTitle: String? = null,
  title: String? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
) {}
