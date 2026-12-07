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
title: "Build native release packages"
sidebar_title: "Build native release packages"
description: "Compile, sign, and publish standalone Android App Bundles, iOS App Store archives, Web distributions, and Flutter packages from an Aether project."
layout: "default"
---

Once you scaffold and preview your app (see
[Create and preview an app](multiplatform_apps)), `aether build` compiles routes
into Protocol Buffer payloads, stages offline `bundle.bin` assets and design
tokens, validates `client_versions.json`, and generates `NativeViewsRegistry`
bindings for each target platform.

## Platform release builds

=== "Android"

Build and sign the standalone Jetpack Compose harness (`MainActivity` mounts a
full-screen `AetherHost` over pre-bundled offline assets and closes arenas in
`onDestroy()`):

1.  Assemble and launch a debug build on a connected device or API 26+ emulator:

    ```bash
    aether build --platform=android
    cd android && ./gradlew :app:installDebug
    adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
    ```

    You can also open `android/` in Android Studio and click **Run** (or run
    `make build-android` and `make run-android` in a source checkout).

2.  Set `namespace`, `applicationId`, `versionCode`, and `versionName` in
    `android/app/build.gradle.kts`, then generate a release keystore:

    ```bash
    keytool -genkey -v -keystore release.keystore -alias my-release-key \
      -keyalg RSA -keysize 2048 -validity 10000
    ```

3.  Point `signingConfigs.create("release")` in `android/app/build.gradle.kts`
    to `release.keystore` with `isMinifyEnabled = true`, compile production
    layouts, and assemble the signed Android App Bundle (`.aab`):

    ```bash
    aether build --mode=production --platform=android
    cd android && ./gradlew :app:bundleRelease
    ```

    For a developer host (`"app_kind": "dev_host"`) headed to Google Play, pass
    `--distribution store` so the bundle stamps
    `sandbox.external_routes.store.allow`.

4.  Upload `android/app/build/outputs/bundle/release/app-release.aab` in the
    [Google Play Console](https://play.google.com/console) under **Release** >
    **Production**.

=== "iOS"

Build and archive the standalone SwiftUI harness (`ContentView` initializes
SQLite `LayoutCache`, loads `Bundle.main` offline layouts, and mounts
`AetherHost`):

1.  Compile layouts and run on the iOS Simulator:

    ```bash
    aether build --platform=ios
    xcrun simctl boot "iPhone 16 Pro"
    xcodebuild -scheme AetherApp \
      -destination "platform=iOS Simulator,name=iPhone 16 Pro"
    ```

    You can also run `open ios` and press `Cmd+R` in Xcode (or `make build-ios`
    and `make run-ios` in a source checkout).

2.  Register an App ID in [Apple Developer](https://developer.apple.com) under
    **Certificates, Identifiers and Profiles**, and set `CFBundleIdentifier` in
    `ios/Info.plist`.

3.  Open `ios/` in Xcode, select the **AetherApp** target, open **Signing and
    Capabilities**, enable **Automatically manage signing**, and choose your
    team.

4.  Compile the production layout bundle:

    ```bash
    aether build --mode=production --platform=ios
    ```

    For a developer host (`"app_kind": "dev_host"`) headed to TestFlight or the
    App Store, pass `--distribution store`.

5.  In Xcode, select **Any iOS Device (arm64)**, choose **Product** >
    **Archive**, click **Distribute App** > **App Store Connect** > **Upload**,
    and submit in [App Store Connect](https://appstoreconnect.apple.com).

=== "Web"

Build a standalone server-rendered or static web distribution:

1.  Compile the production web bundle:

    ```bash
    aether build --mode=production --platform=web
    ```

    The bundler writes pre-rendered HTML, content-hashed stylesheets, and the
    minified Direct-DOM runtime (under `8 kB` gzipped for declarative pages,
    under `40 kB` for full SPAs) under `dist/_aether/` and mounts the root
    screen in `<div id="aether-root">`.

2.  Upload `dist/` to a static bucket/CDN or serve it dynamically: see
    [Deploy to CDN and static hosts](production) and
    [Configure the server](server).

=== "Flutter"

Build and package the opt-in Flutter standalone harness (`AppScreen` loads
offline bundles from `assets/aether/` via `AppBundle.load()` and subscribes to
SSE updates):

1.  Verify your Flutter SDK (`3.24+`) and stage the project:

    ```bash
    aether doctor --platform=flutter
    aether build --platform=flutter
    cd flutter && flutter run
    ```

2.  Compile production layouts and build release artifacts:

    ```bash
    aether build --mode=production --platform=flutter
    cd flutter && flutter build appbundle   # or flutter build ipa / web
    ```

## Lean binary size and store checks

*   **Strip the JS engine (`"scripting": "disabled"`)**: Declarative screens
    compile to CEL ASTs and typed commands; disabling scripting links the lean
    native core (`~380 KB` vs. `~1.9 MB` compressed). See
    [Dialect differences and lean mode](compatibility).
*   **Store distribution policy (`--distribution store`)**: Enforces
    `sandbox.external_routes.store.allow`, rejects `"*"` wildcards, and refuses
    stale prebuilt bundles (`AE6001`–`AE6005`).
*   **Toolchain preflight**: Run `aether doctor` in CI before native packaging
    to verify JDK 17, Android SDK, Xcode, or Flutter versions.

## What's next

*   [Deploy to CDN and static hosts](production): Publish over-the-air `.pb`
    updates and static web bundles without shipping a new store binary.
*   [Configure the server](server): Enable live SSE channels, server actions, or
    in-process C-ABI FFI.
*   [Push notifications](notifications): Wire FCM, APNs, and Web Push
    credentials for production builds.
