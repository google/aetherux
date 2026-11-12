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

@file:Suppress("PackageName")

package com.google.aetherux

import android.os.Looper
import org.junit.rules.TestRule
import org.junit.runner.Description
import org.junit.runners.model.Statement
import org.robolectric.Shadows

/**
 * Runs whatever a test left queued on the main looper once the test, and the Compose rule inside
 * this one, have torn down, before Robolectric resets the looper.
 *
 * Robolectric drops the main looper's pending messages between tests. Compose's main-thread
 * dispatcher (`AndroidUiDispatcher.Main`) is one per process: it posts a single wake-up for all the
 * work queued on it and posts no other until that one runs. A test that ends with the wake-up still
 * pending (a focused text field writes snapshot state as it is disposed) loses it, and the
 * dispatcher never runs again. Its queue holds the coroutine that publishes global snapshot writes
 * (`GlobalSnapshotManager`), so for the rest of the process, state written outside composition (a
 * navigation stack push, a node invalidation after a state change) no longer schedules a
 * recomposition, and later tests read stale layouts. Which tests fail depends on the sharding.
 *
 * Declare it outermost, around the Compose rule:
 * ```
 * @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()
 * @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()
 * ```
 */
class MainLooperDrainRule : TestRule {
  override fun apply(base: Statement, description: Description): Statement =
    object : Statement() {
      override fun evaluate() {
        var failure: Throwable? = null
        try {
          base.evaluate()
        } catch (t: Throwable) {
          failure = t
          throw t
        } finally {
          try {
            Shadows.shadowOf(Looper.getMainLooper()).idle()
          } catch (t: Throwable) {
            // Never mask the test's own failure with one from draining after it.
            if (failure == null) throw t
          }
        }
      }
    }
}
