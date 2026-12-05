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
title: "Embed in iOS"
sidebar_title: "iOS (SwiftUI)"
description: "Install the Aether iOS SwiftUI SDK and embed native A2UI or server-driven surfaces with AetherHost."
layout: "default"
---

Install the `AetherSwiftUI` Swift package (`AetherUXSdk`) to embed live A2UI
and server-driven surfaces inside any SwiftUI `View`, `.sheet`, or
`UIHostingController`. Surfaces render directly through SwiftUI with no
`WKWebView` and no JavaScript bridge on declarative routes.

## Before you begin

*   **Deployment target**: iOS 16.0 or higher.
*   **Swift toolchain**: Swift 5.9 or higher (Swift 6 strict concurrency ready).

## Install the SDK

Add the `AetherSwiftUI` package targeting `client/ios/swiftui/Package.swift`
from a release checkout or Git URL in `Package.swift` (or via Xcode's **File**
> **Add Package Dependencies**):

<!-- snippet: skip -->

```swift
dependencies: [
  .package(path: "../aetherux/client/ios/swiftui")
],
targets: [
  .target(
    name: "YourApp",
    dependencies: [
      .product(name: "AetherUXSdk", package: "AetherSwiftUI")
    ]
  )
]
```

The package bundles `AetherClientCoreSharedFFI.xcframework` for the shared Rust
core. The declarative iOS SDK adds `3.3 MB` compressed to an `.ipa`, or
`4.8 MB` with the embedded JavaScript engine for scripted routes. See
[Why Aether](why#runtime-cost) for the full breakdown.

## Embed `AetherHost`

Mount `AetherHost` inside any SwiftUI view, apply a compiled layout payload
with `applySerializedLayout`, synchronize host state through `StateStore`, and
register callbacks with `HostFunctionRegistry`:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let layoutBytes: Data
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
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewportState,
        stateStore: stateStore
      )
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

## Configure trust, state, and host callbacks

*   **Explicit route trust (`RouteTrust`)**: Pass `.hostOwned` for first-party
    routes owned by your backend, or
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` to confine
    dynamic or agent-generated UI to `sandbox.*` state keys and an explicit RPC
    allowlist.
*   **Bidirectional state (`StateStore`)**: Push Swift state into the embedded
    surface with `stateStore.setState(key:value:)` and observe surface changes
    through `ObservableStateStore`.
*   **Host callbacks (`HostFunctionRegistry`)**: Register Swift closures with
    `HostFunctionRegistry.shared.register("...")` so layouts can invoke Apple
    Pay sheets, navigation, or analytics via `Aether.host("...")`. See
    [Call host functions](host_functions).
*   **Custom native views**: Expose existing SwiftUI or `UIViewRepresentable`
    components (such as MapKit, RealityKit, or Lottie views) as version-gated
    packages with automatic fallback on older builds. See
    [Register native views](native_views).

## Troubleshoot

*   **Unified runtime logs**: During development, the iOS SDK forwards uncaught
    exceptions and formatted backtraces to `aether dev`. Inspect them in the
    Studio **Console** tab or run `aether logs --source ios`.
*   **Missing XCFramework**: If you build from a source checkout rather than a
    release tarball, run `make build-ios` first to stage
    `Frameworks/AetherClientCoreSharedFFI.xcframework`.

## What's next

*   Stream live agent responses into `AetherHost` in
    [Stream live A2UI surfaces](a2ui).
*   Build and ship a standalone iOS app in
    [Create and preview an app](multiplatform_apps).
*   Review iOS runtime internals in
    [`client/ios/swiftui/README.md`](https://github.com/google/aetherux/blob/main/client/ios/swiftui/README.md).
