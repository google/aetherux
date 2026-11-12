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
name: aether_swift_genui
description: Generates idiomatic, layout-verified Aether SwiftUI (.swift) screens from functional prompts using View structs, @State/@Binding/@AppStorage/@SceneStorage, ForEach, Canvas, and postfix modifiers.
---

# Aether SwiftUI — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether SwiftUI (`.swift`) screen or component
from a functional prompt.

## Core Rules

1.  **Entrypoint & Reactive Property Wrappers**:
    -   Import `SwiftUI` (and `Aether` when using `@Screen`, `AetherTheme`, or
        `Aether.*` APIs) and define a `struct ComponentName: View` with
        `var body: some View`.
    -   Declare screen state with `@State private var count = 0`, session state
        with `@SceneStorage("draft") private var draft = ""`, and persistent
        state with `@AppStorage("items") private var items: [String] = []`.
    -   Do **not** import `UIKit`, `AppKit`, `Combine`, or use `URLSession`,
        `FileManager`, `UserDefaults`, or `Thread.sleep` (`AE2002`).
2.  **`@ViewBuilder` Structure & Collections (`ForEach`, `LazyVGrid`)**:
    -   Use idiomatic SwiftUI layout containers
        (`VStack(alignment: .leading, spacing: 12)`, `HStack(spacing: 8)`,
        `ZStack`, `ScrollView`, `LazyVGrid`, `Spacer()`, `Divider()`).
    -   Inside `@ViewBuilder` closures, use `if` / `else if` / `else`, `switch`,
        and `ForEach(items) { item in ... }` or
        `ForEach(0..<count, id: \.self) { i in ... }`.
    -   For responsive viewports, read `@Environment(\.horizontalSizeClass)` or
        `GeometryReader` / `Aether.viewportWidth >= 600` to switch between
        horizontal `HStack` and vertical `VStack` layouts.
3.  **Controls, Postfix Modifiers & Inside-Out Ordering**:
    -   Remember SwiftUI's inside-out modifier order: `.padding(16)` *before*
        `.background(...)` and `.clipShape(RoundedRectangle(cornerRadius: 12))`
        pads inside the card; `.padding(...)` *after* `.background(...)` acts as
        outer margin.
    -   Bind controls with `$state` (`TextField("Label", text: $text)`,
        `Toggle("Alerts", isOn: $enabled)`, `Slider(value: $val, in: 0...100)`,
        `Picker("Plan", selection: $plan) { ... }`).
    -   **No overlapping or nested clickable targets (`AE6202`)**: Never attach
        `.onTapGesture` to a container `HStack` or `VStack` that already holds
        child `Button` or `Toggle` views, and separate sibling controls with
        `spacing: 8` or explicit `.padding(...)`.
    -   **Layer overlays inside `ZStack` (`AE6104`)**: Place centered readouts
        or badges together with `Canvas` / ring indicators inside `ZStack` with
        explicit `.frame(width: D, height: D)`.
    -   **No horizontal overflow or clipped containers (`AE6101`–`AE6105`)**:
        Give `Canvas` and progress bars explicit non-zero `.frame(...)` sizes
        (`AE6101`), use `.frame(maxWidth: .infinity, alignment: .leading)` on
        flexible text columns inside `HStack` rows (`AE6102`), avoid fixed
        narrow widths on short badges (`AE6105`), and avoid tight fixed heights
        on multi-line cards (`AE6103`).
    -   **Clear interactive labels**: Provide clear visible button labels or
        `.accessibilityLabel("...")` on icon-only controls so users and
        interactive test scripts can target every control unambiguously.
