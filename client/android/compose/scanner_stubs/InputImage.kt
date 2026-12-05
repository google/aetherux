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

package com.google.mlkit.vision.common

import android.media.Image

/** Test-only signature of ML Kit's input image. */
class InputImage private constructor() {
  companion object {
    fun fromMediaImage(image: Image, rotationDegrees: Int): InputImage = InputImage()
  }
}
