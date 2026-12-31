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

import java.util.IdentityHashMap

/**
 * Hands something that happened in the app (a file opened from another app, a keyboard shortcut) to
 * the script of the screen on display, which listens with `Aether.onHostEvent(type, handler)`.
 *
 * ```kotlin
 * HostEvents.emit(stateStore, "file-opened", """{"uri": "content://..."}""")
 * ```
 */
object HostEvents {
  private val lock = Any()
  private val wakes = IdentityHashMap<StateStore, () -> Unit>()

  /**
   * Sends an event to [stateStore]'s screen. [payloadJson] is what the handler gets, as JSON; empty
   * means `null`. Call it from any thread.
   *
   * An event nobody listens for yet is held, so one sent at a cold start or just before a
   * navigation is not lost. It goes to the first trusted route with a listener for [type]. At most
   * 64 events and 1 MiB are held; past that the oldest are dropped.
   *
   * Returns false when the event was refused: [type] is empty or over 256 bytes, the payload is not
   * JSON of at most 256 KiB and 16 levels, the store is closed, or it shows an MCP App or another
   * origin's app.
   */
  @JvmStatic
  @JvmOverloads
  fun emit(stateStore: StateStore, type: String, payloadJson: String = ""): Boolean {
    val held =
      try {
        !stateStore.isClosed && stateStore.holdHostEvent(type, payloadJson)
      } catch (e: IllegalStateException) {
        false // Closed meanwhile.
      }
    if (held) synchronized(lock) { wakes[stateStore] }?.invoke()
    return held
  }

  /** Calls [wake] now and after every event, in place of the store's previous one. */
  internal fun subscribe(store: StateStore, wake: () -> Unit) {
    synchronized(lock) { wakes[store] = wake }
    wake()
  }

  internal fun clear(store: StateStore) {
    synchronized(lock) { wakes.remove(store) }
  }
}
