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

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.google.aetherux.render.AetherBundleRunner
import com.google.aetherux.render.AppPolicy
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthPolicy
import com.google.aetherux.render.MediaAppPolicy
import com.google.aetherux.render.MediaSessions
import com.google.aetherux.render.Notifications
import com.google.aetherux.render.NotificationsPolicy
import com.google.aetherux.render.OfflinePolicy
import com.google.aetherux.render.OfflineQueue
import com.google.aetherux.render.RouteResolver
import com.google.common.truth.Truth.assertThat
import java.io.File
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class AetherBundleRunnerTest {

  @Test
  fun bindsPersistentStorageSoStorageKeysSurviveRestart() {
    val context = ApplicationProvider.getApplicationContext<Context>()
    var nativeViewsCalls = 0
    var hostFnCalls = 0
    var telemetryCalls = 0

    AetherBundleRunner(
      context = context,
      onRegisterNativeViews = { nativeViewsCalls += 1 },
      onRegisterHostFunctions = { hostFnCalls += 1 },
      onConfigureTelemetry = { telemetryCalls += 1 },
    ).use { first ->
      first.registerHooks()
      first.registerHooks()
      first.stateStore.setState("storage.theme", "dark")
    }

    assertThat(nativeViewsCalls).isEqualTo(1)
    assertThat(hostFnCalls).isEqualTo(1)
    assertThat(telemetryCalls).isEqualTo(1)

    AetherBundleRunner(context = context).use { second ->
      assertThat(second.stateStore.getState("storage.theme")).isEqualTo("dark")
    }
  }

  @Test
  fun loadBundleResetsPoliciesWhenAbsentAndAppliesProvidedBundle() {
    val context = ApplicationProvider.getApplicationContext<Context>()
    val bundleFile =
      listOf(
          "client/android/compose/test/test_bundle.pb",
          "test_bundle.pb",
          "../client/android/compose/test/test_bundle.pb",
        )
        .map { File(it) }
        .firstOrNull { it.exists() }
        ?: run {
          val srcDir = System.getenv("TEST_SRCDIR") ?: "."
          File(srcDir).walkTopDown().firstOrNull { it.name == "test_bundle.pb" }
        }
    assertThat(bundleFile?.exists()).isTrue()
    val bundleBytes = bundleFile!!.readBytes()

    AetherBundleRunner(context = context).use { runner ->
      MediaSessions.policy = MediaAppPolicy(true, true, listOf("cast"), "app")
      OfflineQueue.policy = OfflinePolicy(listOf("/api/test"))
      assertThat(runner.loadBundle(initialRoute = "ScrollRepeatingFeeds", bundleBytes = null))
        .isNull()
      assertThat(RouteResolver.appPolicy).isEqualTo(AppPolicy.CLOSED)
      assertThat(MediaSessions.policy).isEqualTo(MediaAppPolicy.CLOSED)
      assertThat(Auth.policy).isEqualTo(AuthPolicy.CLOSED)
      assertThat(Notifications.policy).isEqualTo(NotificationsPolicy.CLOSED)
      assertThat(OfflineQueue.policy).isEqualTo(OfflinePolicy.CLOSED)

      val resolved =
        runner.loadBundle(initialRoute = "ScrollRepeatingFeeds", bundleBytes = bundleBytes)
      assertThat(resolved).isNotNull()
      assertThat(resolved!!.routeKey).isEqualTo("ScrollRepeatingFeeds")
      assertThat(resolved.layoutBytes.isNotEmpty()).isTrue()
    }
  }
}
