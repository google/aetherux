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

import AetherUXSdk
import SwiftUI

#if canImport(UIKit)
  import UIKit
#endif

@main
struct AetherApp: App {
  #if os(iOS)
    @UIApplicationDelegateAdaptor(AetherAppDelegate.self) private var appDelegate
  #endif

  init() {
    // Register native view packages (and their host functions) before the app's own
    // `src/host_functions/ios.swift` so app-authored handlers win on override.
    HostModel.registerNativeViewsIfNeeded()
    AppHostFunctions.registerAll()
  }

  var body: some Scene {
    WindowGroup {
      ContentView()
        #if os(macOS)
          .frame(minWidth: 900, minHeight: 640)
        #endif
    }
  }
}
