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

package com.google.mlkit.vision.codescanner

import android.content.Context
import com.google.android.gms.tasks.Task
import com.google.mlkit.vision.barcode.common.Barcode

/** Options for the system code scanner. */
class GmsBarcodeScannerOptions private constructor() {
  class Builder {
    fun setBarcodeFormats(format: Int, vararg moreFormats: Int): Builder = this

    fun enableAutoZoom(): Builder = this

    fun allowManualInput(): Builder = this

    fun build(): GmsBarcodeScannerOptions = GmsBarcodeScannerOptions()
  }
}

/** The system code scanner UI. */
interface GmsBarcodeScanner {
  fun startScan(): Task<Barcode>
}

object GmsBarcodeScanning {
  fun getClient(context: Context): GmsBarcodeScanner = throw UnsupportedOperationException()

  fun getClient(context: Context, options: GmsBarcodeScannerOptions): GmsBarcodeScanner =
    throw UnsupportedOperationException()
}
