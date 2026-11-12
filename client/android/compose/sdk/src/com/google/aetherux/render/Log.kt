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

package com.google.aetherux.render

/**
 * Logging for the SDK.
 *
 * The SDK used to write diagnostics with `println` and `System.err.println`, which on Android is
 * worse than it looks. Neither honours a log level, so the interpolated message was built on every
 * call whether or not anyone would ever read it, and several of those calls sit on a per-node or
 * per-frame path. The cost of a trace on that path is not the write, it is the `StringBuilder` and
 * the temporary `String` that the interpolation allocates before the write is even attempted.
 *
 * Logcat is also world-readable to anyone with adb, so anything the SDK writes there is effectively
 * public. Server-authored content and internal identifiers do not belong in it.
 */
internal object Log {
  private const val TAG = "AetherUX"

  /**
   * Whether [v] tracing is emitted. Off unless a developer turns it on.
   *
   * `@Volatile` because rendering and the network callbacks that read this run on different
   * threads, and a developer flipping it from a debug menu should take effect without waiting for a
   * cache line to make its way across.
   */
  @Volatile @JvmStatic var verbose: Boolean = false

  /**
   * Developer tracing, discarded unless [verbose] is on.
   *
   * The message arrives as a lambda and the function is inlined, so when tracing is off the
   * interpolation never runs and nothing is allocated. This is the only form that is safe to call
   * per node or per frame.
   */
  inline fun v(message: () -> String) {
    if (verbose) android.util.Log.d(TAG, message())
  }

  /** A rare, developer-relevant event (e.g. a language switch); never per node or per frame. */
  fun i(message: String) {
    android.util.Log.i(TAG, message)
  }

  /** A recoverable problem: something was skipped, but rendering continues. */
  fun w(message: String) {
    android.util.Log.w(TAG, message)
  }

  /** A problem a developer needs to see even with tracing off. */
  fun e(message: String) {
    android.util.Log.e(TAG, message)
  }

  /**
   * As [e], with the throwable attached rather than flattened into the message. `printStackTrace`
   * writes to stderr, which on Android is not captured, so the traces the SDK used to print were
   * going nowhere.
   */
  fun e(message: String, t: Throwable) {
    android.util.Log.e(TAG, message, t)
  }
}
