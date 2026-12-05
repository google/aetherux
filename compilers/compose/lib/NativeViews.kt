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

// Built-in native views: a camera preview and an app-registered `NativeView`. Each native view
// package's own stub lives in its folder (`native_views/<pkg>/dialects/<Component>.kt`) and
// compiles into this library alongside this file.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** A barcode the camera recognized: its decoded `data` and symbology `format` (`"qr"`, ...). */
data class BarcodeEvent(val data: String? = null, val format: String? = null)

/**
 * A live camera preview (`facing` is `"back"` or `"front"`); `onBarcodeScanned` runs for each
 * barcode it recognizes, and `content` draws over the preview.
 */
@Composable
fun CameraView(
  facing: String = "back",
  modifier: Modifier = Modifier,
  onBarcodeScanned: ((BarcodeEvent) -> Unit)? = null,
  content: @Composable () -> Unit = {},
) {}

/**
 * A native view the app registers under `type` (`src/native_views/<type>`), with `props` passed to
 * it; `fallback` renders where the platform has no implementation.
 */
@Composable
fun NativeView(
  type: String,
  modifier: Modifier = Modifier,
  props: Map<String, Any?> = emptyMap(),
  fallback: (@Composable () -> Unit)? = null,
) {}
