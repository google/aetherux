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
title: "iOS integration"
layout: "default"
---

Aether's iOS SDK (`AetherUXSdk`) renders precompiled binary UI layouts and live
[A2UI](a2ui) agent surfaces directly through native SwiftUI views—with no
`WKWebView` and no JavaScript bridge on declarative routes. You can embed
`AetherHost` inside a single card, `.sheet`, or `UIHostingController` in
an existing iOS app, or build and ship a standalone iOS app from the CLI.

> [!TIP] In addition to targeting iOS as a client runtime, your team can author
> cross-platform screens directly in SwiftUI (`struct Screen: View` with
> `@State`, `@AppStorage`, `@SceneStorage`, and `@ViewBuilder`) by running
> `bin/aether init my-app --dialect=swiftui` or
> `bin/aether migrate <src> --from=swiftui`. Every `.swift` route compiles
> without Xcode to the same native payloads across Android, iOS, Web, and
> Flutter.

## Embed `AetherHost` in an existing iOS app

Mount `AetherHost` inside any existing SwiftUI `View` (or wrap it in
`UIHostingController` for UIKit screens) to render an over-the-air server-driven
surface or a sandboxed A2UI agent card alongside your existing native views:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let cartTotalCents: Int
  let onApplyCoupon: @Sendable (String) -> Void

  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()

  public var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Recommended offer")
        .font(.headline)

      AetherHost(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned
      )
    }
    .padding(16)
    .onAppear {
      stateStore.setState(key: "cart.total_cents", value: String(cartTotalCents))
      HostFunctionRegistry.shared.register("shop.applyCoupon") { call in
        if let code = call.args["code"] {
          onApplyCoupon(code)
        }
        return nil
      }
    }
    .onChange(of: cartTotalCents) { newValue in
      stateStore.setState(key: "cart.total_cents", value: String(newValue))
    }
    .onDisappear {
      HostFunctionRegistry.shared.unregister("shop.applyCoupon")
    }
  }
}
```

Key integration points when embedding in an existing iOS app:

*   **Explicit route trust (`RouteTrust`)**: Pass `.hostOwned` for first-party
    routes bundled or served by your backend, or
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` to confine
    dynamic or agent-generated UI to `sandbox.*` state keys and an explicit RPC
    allowlist.
*   **Bidirectional state (`StateStore`)**: Push Swift state into the embedded
    surface with `stateStore.setState(key:value:)` and read or observe updates
    through `ObservableStateStore`.
*   **Host callbacks (`HostFunctionRegistry`)**: Register Swift closures with
    `HostFunctionRegistry.shared.register("...")` so layouts can trigger native
    Apple Pay sheets, navigation transitions, or analytics calls via
    `Aether.host("...")`. See [Host functions](host_functions).
*   **Custom native views**: Expose existing SwiftUI or `UIViewRepresentable`
    components (such as MapKit, RealityKit, or Lottie views) as versioned native
    view packages with automatic server-side fallback for older App Store
    builds. See [Native views](native_views).

## Build and release a greenfield iOS app

If you're building a greenfield multiplatform app across Android, iOS, Web, and
Flutter—or launching the iOS harness to test embedded routes—you can scaffold
and build the project from `apps/templates/blank/ios` without manually
configuring Xcode project files:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

During the build, the toolchain performs seven steps automatically:

1.  Compiles Compose, SwiftUI, JSX, and Flutter screens into precompiled binary
    UI layouts.
2. Stages precompiled bundles, design tokens, and styles into `ios/Resources/`.
3. Writes server network settings from `aether_app_config.json` into `Resources/aether_network_config.json`.
4. Writes app branding into `Info.plist` (`CFBundleDisplayName` and `CFBundleName`).
5. Generates the Apple Asset Catalog (`Assets.xcassets/AppIcon.appiconset`) from `src/icon.svg`.
6. Resolves the app's native view packages, validates them against `client_versions.json`, and generates `NativeViewsRegistry.swift` from the package manifests.
7. Builds the Swift package harness.

### Mount `AetherHost` in a standalone `ContentView`

In a standalone app, `ContentView.swift` initializes persistent SQLite layout
caching and mounts `AetherHost` as the root view:

<!-- snippet: host
enum NativeViewsRegistry { static func registerAll() {} }
func loadNetworkConfig() {}
func loadOfflineBundle() {}
func startLiveStreamListener() {}
-->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()
  @State private var isReady = false
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = StorageProvider(databasePath: dbPath) {
      try? cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: 52_428_800,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
    }
    return cache
  }()

  public init() {}

  public var body: some View {
    NavigationStack {
      Group {
        if isReady {
          AetherHost(
            viewportState: viewportState,
            stateStore: stateStore,
            trust: .hostOwned,
            layoutCache: layoutCache
          )
        } else {
          ProgressView("Loading app...")
        }
      }
      .onAppear {
        loadNetworkConfig()
        NativeViewsRegistry.registerAll()
        loadOfflineBundle()
        startLiveStreamListener()
      }
    }
  }
}
```

### Boot lifecycle

The following diagram illustrates how the iOS client initializes on launch:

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

1. **Offline cold start**: When launched, `ContentView` reads bundled layouts directly from `Bundle.main` resources and renders the first frame locally without waiting for a network response.
2. **Live update stream (SSE)**: In development mode, the app connects to `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` to receive real-time UI updates and state deltas as you edit files.

### Configure networking and branding

The iOS build pipeline reads your project's network and branding settings directly from `aether_app_config.json`:

*   **Network configuration**: Configure the host and port in the `server` block
    of `aether_app_config.json`. The build script writes the endpoint
    configuration for the iOS Simulator:

    ```json
    {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

* **App branding**: The build script populates `CFBundleDisplayName` and `CFBundleName` in `Info.plist` from the `"name"` property in `aether_app_config.json`.

## Run during development

### Start the development server

To enable live SSE hot reloading while developing, start the Aether development server:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> The iOS Simulator shares your Mac's network stack and connects to `127.0.0.1:8080` directly.

### Run from Xcode

1. Open the project in Xcode:

   ```bash
   open apps/my-app/ios
   ```

2.  Select a simulator target in the top toolbar (for example, **iPhone 16
    Pro**).
3. Press `Cmd+R` to build and run.

### Run from the command line

You can also boot the simulator and build the app from your terminal using `xcrun` and `xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 16 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 16 Pro"
```

## Ship a production release

### Configure the bundle identifier

1. Sign in to [Apple Developer](https://developer.apple.com), navigate to **Certificates, Identifiers & Profiles**, and register an **App ID** (for example, `com.yourcompany.myapp`).
2. Update `CFBundleIdentifier` in `apps/my-app/ios/Info.plist`:

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### Configure Xcode signing

1. Open `apps/my-app/ios` in Xcode.
2. Select the **AetherApp** target and open the **Signing & Capabilities** tab.
3. Enable **Automatically manage signing** and select your Apple Developer **Team**.

### Build the production layout bundle

Compile the production Aether layout bundle:

```bash
bin/aether build --mode=production --app=my-app
```

For a developer host (`"app_kind": "dev_host"`) headed to the App Store or
TestFlight, add `--distribution store` so the bundle carries
`sandbox.external_routes.store.allow` instead of `allow`.

### Archive and upload

1. Set the run destination in the Xcode toolbar to **Any iOS Device (arm64)**.
2. Select **Product** > **Archive**.
3. When the Organizer window opens, click **Distribute App**.
4. Select **App Store Connect** and click **Upload**.

### Submit to App Store Connect

1. Open [App Store Connect](https://appstoreconnect.apple.com), select **My Apps**, and choose your app.
2. Verify the uploaded build in **TestFlight**.
3. Complete your App Store listing metadata (screenshots, description, keywords, and privacy details).
4. Attach the build and click **Submit for Review**.

## Inspect runtime errors and logs

During development, the iOS SDK captures uncaught runtime exceptions and forwards them to the development server:

* **Crash reporting**: Captures uncaught exceptions with formatted backtraces on iOS Simulators and connected devices.
*   **Unified logs**: Captured iOS errors appear in the Studio **Console** tab
    and can be queried from your terminal with `bin/aether logs --source ios`.
