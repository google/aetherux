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

package com.google.android.gms.tasks

/** The asynchronous result `GmsBarcodeScanner.startScan` returns. */
abstract class Task<T> {
  abstract fun addOnSuccessListener(listener: OnSuccessListener<in T>): Task<T>

  abstract fun addOnFailureListener(listener: OnFailureListener): Task<T>

  abstract fun addOnCanceledListener(listener: OnCanceledListener): Task<T>

  abstract fun addOnSuccessListener(
    executor: java.util.concurrent.Executor,
    listener: OnSuccessListener<in T>,
  ): Task<T>

  abstract fun addOnCompleteListener(listener: OnCompleteListener<T>): Task<T>
}

fun interface OnSuccessListener<T> {
  fun onSuccess(result: T)
}

fun interface OnFailureListener {
  fun onFailure(e: Exception)
}

fun interface OnCanceledListener {
  fun onCanceled()
}

fun interface OnCompleteListener<T> {
  fun onComplete(task: Task<T>)
}
