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

Aether provides a configuration-driven iOS client pipeline built on SwiftUI, with offline asset bundling and live Server-Sent Events (SSE) hot reload.

## Scaffold and build

You can scaffold Aether iOS projects from the starter template (`apps/templates/blank/ios`) and build them with the CLI without manually configuring Xcode project files:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

During the build, the toolchain performs the following steps automatically:

1.  Compiles Compose, SwiftUI, JSX, and Flutter screens into precompiled binary
    UI layouts.
2. Stages precompiled bundles, design tokens, and styles into `ios/Resources/`.
3. Writes server network settings from `aether_app_config.json` into `Resources/aether_network_config.json`.
4. Writes app branding into `Info.plist` (`CFBundleDisplayName` and `CFBundleName`).
5. Generates the Apple Asset Catalog (`Assets.xcassets/AppIcon.appiconset`) from `src/icon.svg`.
6. Resolves the app's native view packages, validates them against `client_versions.json`, and generates `NativeViewsRegistry.swift` from the package manifests.
7. Builds the Swift package harness.

> [!TIP] **Authoring screens in SwiftUI (`--dialect=swiftui`):** In addition to
> targeting iOS as a client runtime, teams can author cross-platform Aether
> screens directly in SwiftUI (`struct Screen: View` with `@State`,
> `@AppStorage`, `@SceneStorage`, and `@ViewBuilder`) by scaffolding with
> `bin/aether init my-app --dialect=swiftui` or migrating with
> `bin/aether migrate <src> --from=swiftui`. Every `.swift` route compiles in
> pure Rust with zero Xcode requirement to the same cross-platform UI and SSR
> HTML payloads as Compose, JSX, and Flutter—select the **SwiftUI** tab on any
> documentation page to view side-by-side examples.

## Viewport canvas

The host view (`ContentView.swift`) mounts `UiViewportCanvas` to render compiled layouts natively with SwiftUI:

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @StateObject private var viewportState = ObservableViewportState()
  @State private var stateStore = StateStore.new()
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = AppleStorageProvider(databasePath: dbPath) {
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
    NavigationView {
      VStack {
        if viewportState.hasRoot {
          UiViewportCanvas(
            viewportState: viewportState.underlying,
            stateStore: stateStore,
            scriptModule: nil
          )
        } else {
          ProgressView("Loading Aether App...")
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

## Boot lifecycle

The following diagram illustrates how the iOS client initializes on launch:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AetherBundle.load())     │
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

## Networking and branding

The iOS build pipeline reads your project's network and branding settings directly from `aether_app_config.json`:

* **Network configuration**: You configure the host and port in the `server` block of `aether_app_config.json`. The build script writes the endpoint configuration for the iOS Simulator:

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

## Development workflow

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

2. Select a simulator target in the top toolbar (for example, **iPhone 15 Pro - iOS 17**).
3. Press `Cmd+R` to build and run.

### Run from the command line

You can also boot the simulator and build the app from your terminal using `xcrun` and `xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 15 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 15 Pro"
```

## Production release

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

## Runtime error reporting and logs

During development, the iOS SDK captures uncaught runtime exceptions and forwards them to the development server:

* **Crash reporting**: Captures uncaught exceptions with formatted backtraces on iOS Simulators and connected devices.
* **Unified logs**: Captured iOS errors appear in the Studio **Console** tab and can be inspected from your terminal with `bin/aether logs --source ios`.
