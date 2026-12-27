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

import android.os.SystemClock

/**
 * Transient user activation: the browser's model (HTML "transient activation"), the same on iOS
 * (`UserActivation.swift`) and web (`navigator.userActivation`).
 *
 * A user gesture on a viewport opens a short window ([WINDOW_MS]) in which an untrusted route may
 * use capabilities that are safe only when the user asked for them: writing the clipboard (a route
 * acting on its own could silently replace what the user copied, "pastejacking") and opening the
 * share sheet (unprompted, it is spam or phishing under the app's name). Sharing consumes the
 * activation, as `navigator.share` does, so one tap opens one sheet. Reading the clipboard is never
 * allowed on an untrusted route, gesture or not: it would hand over whatever another app copied
 * (passwords, one-time codes). Trusted routes do not consult this.
 *
 * Only a real gesture counts: an action whose trigger is in [GESTURE_TRIGGERS], dispatched by the
 * renderer for user input. A programmatic `click()` on a node does not grant activation, as
 * `element.click()` does not in browsers.
 */
class UserActivation(private val clockMs: () -> Long = { SystemClock.uptimeMillis() }) {
  @Volatile private var gestureAtMs: Long = NONE

  /** Records a user gesture now. */
  fun notifyGesture() {
    gestureAtMs = clockMs()
  }

  /** Whether a gesture happened within the last [WINDOW_MS]. */
  fun isActive(): Boolean {
    val at = gestureAtMs
    if (at == NONE) return false
    val elapsed = clockMs() - at
    return elapsed in 0..WINDOW_MS
  }

  /** Uses up the activation, returning whether there was one (`navigator.share` semantics). */
  @Synchronized
  fun consume(): Boolean {
    if (!isActive()) return false
    gestureAtMs = NONE
    return true
  }

  companion object {
    /** How long a gesture lasts; Chrome's transient activation window. */
    const val WINDOW_MS = 5_000L

    /** Action triggers that come from the user's own input. */
    val GESTURE_TRIGGERS: Set<String> =
      setOf(
        "onTap",
        "onPress",
        "onClick",
        "onDoubleTap",
        "onLongPress",
        "onImageLongPress",
        "onContextMenu",
        "onSubmit",
        "onKeyDown",
        "onKeyUp",
        "onChange",
        "onInput",
      )

    private const val NONE = Long.MIN_VALUE
  }
}

/** Whether [viewportState] holds a live user activation; never without a viewport. */
internal fun hasUserActivation(viewportState: AetherHostState?): Boolean =
  viewportState?.userActivation?.isActive() == true
