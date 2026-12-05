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

package com.google.thirdparty.robolectric.screendiffing

/** Screen capture settings. */
object ScreenCapture {
  /** How a node is drawn to a bitmap. */
  enum class CaptureMode {
    /** The best mode for the platform. */
    AUTO,
    /** A software canvas. */
    SOFTWARE,
    /** The hardware renderer. */
    HARDWARE,
    /** PixelCopy of the window. */
    PIXEL_COPY,
  }
}
