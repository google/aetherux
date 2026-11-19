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

# Aether SwiftUI Showcase Corpus (`src/swiftui`)

This directory contains the 18-route Aether UX reference corpus authored in
idiomatic SwiftUI (`struct Screen: View`, `@State`, `@AppStorage`,
`@SceneStorage`, `@Environment`, and postfix view modifiers). Every route
compiles via `//compilers/swiftui:swift_compiler` into a canonical `UIScreen`
Protobuf binary (`.pb`) in ~1 ms in pure Rust with zero Xcode dependency.

## Authoring Conventions

-   **Views & State:** Define screens as `struct ...Screen: View` with
    `var body: some View`, `@State` for local state, `@FocusState` +
    `.focused($var)` for programmatic input focus, `@AppStorage` for persistent
    storage, `@SceneStorage` for session state, and `$binding` projections for
    two-way controls (`TextField`, `Toggle`, `Slider`, `Picker`) as well as
    entity/resource handles (`$product.update(...)`, `$items.reload(...)`).
-   **Environment, Formatting & Navigation:** Read theme mode via
    `@Environment(\.colorScheme)`, navigation via `NavigationStack(path: $path)`
    +   `NavigationLink(value:)` or `@Environment(\.aetherRouter)`, and
        localization/formatting via `String(localized:)` and Swift `FormatStyle`
        (`.formatted(.number)`, `.formatted(.currency(code:))`,
        `.formatted(.percent)`, `Date(...).formatted(date:time:)`,
        `Calendar.current.date(byAdding: .day, value: -1, to:
        .now)!.formatted(.relative(presentation: .named))`,
        `array.formatted(.list(type: .and))`).
-   **Idiomatic SwiftUI Modifiers, Media & Vector Graphics:** Apply postfix
    modifiers in SwiftUI inside-out wrapping order (`.padding(...)`,
    `.background(..., in: RoundedRectangle(cornerRadius:))`, `.clipShape(...)`,
    `.overlay(...)`), SF Symbols via `Image(systemName:)`, images via stock
    `AsyncImage(url: URL(string: ...))` + `.accessibilityLabel(...)`, media via
    `VideoPlayer(player: AVPlayer(url: URL(string: ...)!))` (`import AVKit`) or
    Aether's `Video(url:poster:)` / `Audio(url:)`, web content via iOS 26 WebKit
    `WebView(page)` + `page.load(html:)` (`import WebKit`), haptics via
    `haptic(.success)`, and custom 2D graphics via
    `Canvas { context, size in ... }` + `Path` (which lower to `NODE_TYPE_SVG`).
    Foreign non-SwiftUI constructs (`Modifier.`, `className`, `BoxStyle`,
    `@Composable`, `StatefulWidget`) are forbidden.
-   **Type-checked:** `showcase_typecheck_test` compiles every screen against
    the real iOS SDK and `compilers/swiftui/lib/AetherSwiftDSL.swift`. Aether
    views have their own names (`Video`, `ScriptCanvas`, `DataTable`, `Svg*`)
    and never shadow a stock type with extra arguments.
