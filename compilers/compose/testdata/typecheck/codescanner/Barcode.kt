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

package com.google.mlkit.vision.barcode.common

/** A barcode the code scanner decoded. */
class Barcode private constructor() {
  val rawValue: String? = null
  val displayValue: String? = null
  val format: Int = FORMAT_UNKNOWN

  companion object {
    const val FORMAT_UNKNOWN = -1
    const val FORMAT_ALL_FORMATS = 0
    const val FORMAT_CODE_128 = 1
    const val FORMAT_CODE_39 = 2
    const val FORMAT_DATA_MATRIX = 16
    const val FORMAT_EAN_13 = 32
    const val FORMAT_EAN_8 = 64
    const val FORMAT_QR_CODE = 256
    const val FORMAT_UPC_A = 512
    const val FORMAT_UPC_E = 1024
    const val FORMAT_PDF417 = 2048
    const val FORMAT_AZTEC = 4096
  }
}
