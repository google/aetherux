<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# Authoring Aether Screens in SwiftUI

Aether compiles standard SwiftUI `View` structs (`.swift`) directly into
cross-platform `UIScreen` Protocol Buffer payloads rendered natively across iOS,
Android, Web, Windows, and Flutter.

## Minimal Screen

```swift
import SwiftUI

@Screen(title: "Counter")
struct CounterScreen: View {
    @State private var count = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Count: \(count)")
                .font(.title2.bold())
                .foregroundStyle(AetherTheme.colors.text)

            HStack(spacing: 8) {
                Button("Decrement") { count -= 1 }
                    .buttonStyle(.bordered)
                Button("Increment") { count += 1 }
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding(20)
    }
}
```

## State, Persistence & Two-Way `$binding`s

-   `@State private var query = ""` — ephemeral screen state.
-   `@AppStorage("theme") private var theme = "dark"` — persistent cross-page
    storage (`storage.theme`).
-   `@SceneStorage("tab") private var tab = 0` — session-scoped state
    (`session.tab`).
-   `@Binding var isOn: Bool` — two-way prop projection on child `View` structs
    (`ChildRow(isOn: $flag)`).
-   `@Environment(\.colorScheme) private var colorScheme` — reactive `"dark"` /
    `"light"` theme token.

## Inside-Out Modifier Ordering

SwiftUI modifiers wrap views from the inside out:

-   `.padding(12).background(Color(hex: 0x1E293B)).cornerRadius(10)` applies
    `12pt` inner padding inside the rounded surface.
-   `.padding(.top, 16)` placed *after* `.background(...)` adds `16pt` outer
    spacing around the painted card.
