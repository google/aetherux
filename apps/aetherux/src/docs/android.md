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
title: "Android integration"
layout: "default"
---

Aether's Android SDK (`com.google.aetherux.render`) renders precompiled binary
UI layouts and live [A2UI](a2ui) agent surfaces directly through Jetpack
Compose—with no `WebView` and no JavaScript bridge on declarative routes. You
can embed `AetherHost` inside a single card, bottom sheet, or route of an
existing Android app, or build and ship a standalone Android app from the CLI.

## Embed `AetherHost` in an existing Android app

Mount `AetherHost` inside any existing Jetpack Compose screen, modal
bottom sheet, or `LazyColumn` item to render an over-the-air server-driven route
or an untrusted A2UI agent card alongside your existing Compose UI:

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
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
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

  // Sync host state into the embedded Aether surface
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route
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

Key integration points when embedding in an existing Android app:

*   **Bidirectional state (`StateStore`)**: Push host state into the surface
    with `stateStore.setState(key, value)` and observe surface changes
    reactively in Compose with `stateStore.observeState(key)`.
*   **Host callbacks (`HostFunctionRegistry`)**: Expose Kotlin callbacks (such
    as opening native checkout sheets, analytics, or navigation) to
    `Aether.host("...")` actions. Untrusted routes can't invoke a host function
    unless you explicitly pass `allowUntrusted = true`. See
    [Host functions](host_functions).
*   **Custom native views**: Wrap existing Jetpack Compose widgets (such as
    maps, media players, or Lottie animations) as version-governed packages so
    server-driven layouts can compose them with automatic fallback rendering on
    older APKs. See [Native views](native_views).
*   **Deterministic disposal**: Both `AetherHostState` and `StateStore`
    implement `AutoCloseable` and release their native Rust arena handles
    immediately in `onDispose` or `Activity.onDestroy()`.

## Build and release a greenfield Android app

If you're building a greenfield multiplatform app across Android, iOS, Web, and
Flutter—or spinning up a dedicated host harness to preview embedded surfaces—you
can scaffold and build the Android client (`client/android/harness`) directly
from the CLI without manually editing Gradle or `AndroidManifest.xml` files:

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

During the build, the toolchain performs six steps automatically:

1.  Compiles Compose, SwiftUI, JSX, and Flutter screens into precompiled binary
    UI layouts.
2. Stages precompiled bundles, design tokens, and styles into APK `assets/`.
3. Writes server network settings from `aether_app_config.json` into `assets/aether_network_config.json` (mapping `127.0.0.1` to `10.0.2.2` for the Android emulator).
4. Generates multi-density launcher icons from `src/icon.svg` (`mipmap-{m,h,xh,xxh,xxxh}dpi` and adaptive icon XML).
5. Resolves the app's native view packages, validates them against `client_versions.json`, and generates `NativeViewsRegistry.kt` from the package manifests.
6. Invokes Gradle to assemble `app-debug.apk`.

### Mount `AetherHost` in a standalone `MainActivity`

In a standalone app, `MainActivity.kt` mounts `AetherHost` as the root
Compose view and closes native arenas when the activity finishes:

<!-- snippet: host
object NativeViewsRegistry { fun registerAll() {} }
fun loadBundledAssets() {}
-->

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.app.native.NativeViewsRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = AetherHostState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        modifier = Modifier.fillMaxSize(),
      )
    }
  }

  override fun onDestroy() {
    viewportState.close()
    stateStore.close()
    layoutCache.close()
    super.onDestroy()
  }
}
```

### Boot lifecycle

The following diagram illustrates how the Android client initializes on launch:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets                           │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **Offline cold start**: When launched, `MainActivity` reads bundled layouts directly from APK assets and renders the first frame locally without waiting for a network round-trip.
2. **Live update stream (SSE)**: In development mode, the app connects to `/_aether/api/v1/subscribe?platform=android` to receive real-time UI subtree updates and state deltas as you edit files.

### Configure networking and branding

The Android build pipeline reads your project's network and branding settings directly from `aether_app_config.json`:

*   **Network configuration**: Configure the host and port in the `server` block
    of `aether_app_config.json`. The build script translates `localhost`
    endpoints to the Android emulator loopback address (`10.0.2.2`)
    automatically:

    ```json
    {
    "host": "10.0.2.2",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

* **App branding**: The build script populates the app label in `res/values/strings.xml` (`@string/app_name`) from the `"name"` property in `aether_app_config.json`.

## Run during development

### Start the development server

To enable live SSE hot reloading while developing, start the Aether development server:

```bash
bin/aether dev --app=my-app
```

### Run from Android Studio

1. Open Android Studio, select **Open**, and navigate to `apps/my-app/android` (or the project root).
2. Select an Android Virtual Device (AVD) running API 26 or later in the toolbar device menu.
3. Click **Run** (`Shift+F10`).

### Run from the command line

You can also install and launch the debug APK from your terminal using Gradle and `adb`:

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## Ship a production release

### Set the application ID and version

In `apps/my-app/android/app/build.gradle.kts`, set your application ID and version numbers:

<!-- snippet: skip -->

```kotlin
android {
  namespace = "com.yourcompany.myapp"

  defaultConfig {
    applicationId = "com.yourcompany.myapp"
    minSdk = 26
    targetSdk = 35
    versionCode = 1
    versionName = "1.0.0"
  }
}
```

### Generate a release keystore

Create a signing key using Java's `keytool`:

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### Configure Gradle signing

Update `apps/my-app/android/app/build.gradle.kts` to reference your release keystore:

<!-- snippet: skip -->

```kotlin
android {
  signingConfigs {
    create("release") {
      storeFile = file("path/to/release.keystore")
      storePassword = System.getenv("KEYSTORE_PASSWORD")
      keyAlias = "my-release-key"
      keyPassword = System.getenv("KEY_PASSWORD")
    }
  }

  buildTypes {
    getByName("release") {
      isMinifyEnabled = true
      signingConfig = signingConfigs.getByName("release")
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
}
```

### Build the release bundle

Compile the production Aether layout bundle and assemble the signed Android App Bundle (AAB):

```bash
# 1. Compile production Aether layouts and tokens
bin/aether build --mode=production --app=my-app

# 2. Assemble the signed release AAB
./gradlew :app:bundleRelease
```

For a developer host (`"app_kind": "dev_host"`) headed to Google Play, add
`--distribution store` to step one so the bundle carries
`sandbox.external_routes.store.allow` instead of `allow`. Gradle writes the
output bundle to
`apps/my-app/android/app/build/outputs/bundle/release/app-release.aab`.

### Upload to Google Play

1. Open the [Google Play Console](https://play.google.com/console) and create or select your application.
2. Complete the store listing details (title, description, screenshots, icon, and privacy policy URL).
3.  Under **Release** > **Production** (or **Internal testing**), create a
    release and upload `app-release.aab`.
4. Review the release summary and roll out your application.

## Inspect runtime errors and logs

During development, the Android SDK captures unhandled exceptions and Compose rendering errors and forwards them to the development server:

* **Crash reporting**: Captures unhandled exceptions, layout attachment errors, and networking failures on connected emulators or physical devices.
*   **Unified logs**: Captured Android errors appear in the Studio **Console**
    tab and can be queried from your terminal with
    `bin/aether logs --source android` without running `adb logcat`.
