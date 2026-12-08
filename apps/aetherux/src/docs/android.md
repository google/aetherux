---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Embed in Android"
sidebar_title: "Android (Compose)"
description: "Install the Aether Android Jetpack Compose SDK and embed native A2UI or server-driven surfaces with AetherHost."
layout: "default"
---

Install `com.google.aetherux:aether-compose` to embed live A2UI and
server-driven surfaces inside any Jetpack Compose screen, modal bottom sheet,
or `LazyColumn` item. Surfaces render directly through Compose with no
`WebView` and no JavaScript bridge on declarative routes.

## Before you begin

*   **Android SDK**: API 26 (Android 8.0) or higher.
*   **Jetpack Compose**: 1.5 or higher.
*   **Kotlin**: 2.1 or higher, with the Compose compiler Gradle plugin.
*   **Java toolchain**: JDK 17 with core library desugaring enabled.

## Install the SDK

1.  Add JitPack to `dependencyResolutionManagement` in `settings.gradle.kts`:

    <!-- snippet: skip -->

    ```kotlin
    dependencyResolutionManagement {
      repositories {
        google()
        mavenCentral()
        maven("https://jitpack.io")
      }
    }
    ```

2.  Enable core library desugaring and add the Aether Compose SDK in your
    module `build.gradle.kts`:

    <!-- snippet: skip -->

    ```kotlin
    android {
      defaultConfig {
        minSdk = 26
      }
      compileOptions {
        isCoreLibraryDesugaringEnabled = true
      }
    }

    dependencies {
      coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
      implementation("com.google.aetherux:aether-compose:1.2.0")
    }
    ```

    To build and install the SDK locally from a repository checkout instead,
    run `./gradlew :client_android_sdk:publishToMavenLocal` and add
    `mavenLocal()` to your repositories block.

The declarative Android SDK adds `2.6 MB` compressed to an existing Compose
app, or `4.2 MB` when bundling the embedded JavaScript engine for scripted
routes. See [Why Aether](why#runtime-cost) for the full breakdown.

## Embed `AetherHost`

Mount `AetherHost` inside any existing `@Composable` function, synchronize host
state through `StateStore`, register callbacks with `HostFunctionRegistry`, and
dispose native arena handles in `onDispose`:

<!-- snippet: host -->

```kotlin
package com.example.shop.checkout

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun CheckoutPromoSection(
  cartTotalCents: Int,
  onApplyCoupon: (String) -> Unit,
) {
  val context = LocalContext.current.applicationContext
  val stateStore = remember { StateStore() }
  val viewportState = remember { AetherHostState() }
  val layoutCache = remember { LayoutCache().apply { initialize(context) } }

  // Sync host state into the embedded Aether surface.
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route.
  DisposableEffect(Unit) {
    HostFunctionRegistry.register("shop.applyCoupon") { call ->
      call.args["code"]?.let(onApplyCoupon)
      null
    }
    RouteResolver.resolveLocal("/promo-banner", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewportState, stateStore, layoutCache)
    }

    onDispose {
      HostFunctionRegistry.unregister("shop.applyCoupon")
      viewportState.close()
      stateStore.close()
      layoutCache.close()
    }
  }

  Column(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Text("Recommended offer", style = MaterialTheme.typography.titleMedium)
    AetherHost(
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      modifier = Modifier.fillMaxWidth(),
    )
  }
}
```

## Connect state, host functions, and native views

*   **Bidirectional state (`StateStore`)**: Push Kotlin state into the surface
    with `stateStore.setState(key, value)` and observe surface changes in
    Compose with `stateStore.observeState(key)`.
*   **Host callbacks (`HostFunctionRegistry`)**: Expose Kotlin actions (such as
    native checkout sheets, analytics, or navigation) to `Aether.host("...")`.
    Untrusted routes can't invoke a host function unless you pass
    `allowUntrusted = true`. See [Call host functions](host_functions).
*   **Custom native views**: Wrap existing Compose widgets (maps, media
    players, or Lottie animations) as version-gated packages with automatic
    fallback on older APKs. See [Register native views](native_views).
*   **Deterministic disposal**: `AetherHostState`, `StateStore`, and
    `LayoutCache` implement `AutoCloseable` and release their Rust arena
    handles immediately in `onDispose` or `Activity.onDestroy()`.

## Troubleshoot

*   **Unified runtime logs**: During development, the SDK forwards unhandled
    exceptions and layout attachment errors to `aether dev`. Query them with
    `aether logs --source android` without running `adb logcat`.
*   **R8 release shrinking**: The AAR bundles `consumerProguardFiles` to keep
    JNI entry points (`AetherJniBridge`, `UpbNodeAccessors`, and
    `StateChangeListener`) automatically when `isMinifyEnabled = true`.

## What's next

*   Stream live agent responses into `AetherHost` in
    [Stream live A2UI surfaces](a2ui).
*   Build and ship a standalone Android app from scratch in
    [Create and preview an app](multiplatform_apps).
*   Review Android runtime internals in
    [`client/android/compose/README.md`](https://github.com/google/aetherux/blob/main/client/android/compose/README.md).
