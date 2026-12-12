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

# Author Aether screens in SwiftUI

Aether compiles standard SwiftUI `View` structs (`.swift`) directly into
cross-platform `UIScreen` Protocol Buffer payloads rendered natively across
Android, iOS, Web, and Flutter.

## Minimal screen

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

## State, persistence, and two-way `$binding`s

-   `@State private var query = ""` — ephemeral screen state.
-   `@AppStorage("theme") private var theme = "dark"` — persistent cross-page
    storage (`storage.theme`).
-   `@SceneStorage("tab") private var tab = 0` — session-scoped state
    (`session.tab`).
-   `@Binding var isOn: Bool` — two-way prop projection on child `View` structs
    (`ChildRow(isOn: $flag)`).
-   `@Environment(\.colorScheme) private var colorScheme` — reactive `"dark"` /
    `"light"` theme token.

## Inside-out modifier ordering

SwiftUI modifiers wrap views from the inside out:

-   `.padding(12).background(Color(red: 30 / 255, green: 41 / 255, blue: 59 /
    255)).cornerRadius(10)` applies `12pt` inner padding inside the rounded
    surface.
-   `.padding(.top, 16)` placed *after* `.background(...)` adds `16pt` outer
    spacing around the painted card.

## Animations and transitions

-   `.animation(.bouncy, value: on)` animates the view's opacity, transform, and
    background when `on` changes. `.smooth`, `.snappy`, `.bouncy`, and
    `.default` use each platform's own spring; `.spring(response:dampingFraction:)`,
    `.interpolatingSpring(stiffness:damping:)`, and
    `.smooth(duration:extraBounce:)` set an explicit spring; `.easeInOut(duration:)`,
    `.linear(duration:)`, and `.timingCurve(...)` set a curve.
-   `.transition(.opacity)` (`.scale`, `.offset(x:y:)`, `.move(edge:)`, `.slide`,
    `.push(from:)`, `.asymmetric(insertion:removal:)`, `.combined(with:)`) on a
    view inside `if` animates its entrance and exit. `.move(edge:)`, `.slide`
    and `.push(from:)` move by the view's full size. An entrance also plays on the screen's first paint.
-   `withAnimation(.snappy) { expanded.toggle() }`: every view in the same
    `View` whose `.opacity`, `.scaleEffect`, `.rotationEffect`, `.offset`,
    `.background`, or `.foregroundColor` reads a state the block writes
    (directly or through a computed property) animates those modifiers with the
    block's animation (`withAnimation { }` is `.default`; `withAnimation(nil)`
    does not animate), unless the view has an `.animation(_:value:)` of its
    own. Other changes jump: `.frame` sizes, content
    (`Text(expanded ? "Less" : "More")`), and views in another `View`
    that receive the state as a `let` or `@Binding`. An animation without a
    declarative equivalent (`.repeatForever()`) is an `AE2002` warning. An `if`
    on such a state fades its views in and out (SwiftUI's default `.opacity`),
    or runs their own `.transition`, with the block's animation.

## Stock SwiftUI first, Aether views by name

Every screen is Swift an iOS developer can compile: `lib/AetherSwiftDSL.swift`
declares the Aether-only APIs, and
`apps/aetherux/src/swiftui:showcase_typecheck_test` compiles the showcase
against the real iOS SDK with it. Aether views have their own names, so a stock
type always means Apple's:

| Need         | Stock SwiftUI                    | Aether (no stock equivalent)                       |
| :----------- | :------------------------------- | :------------------------------------------------- |
| Image        | `AsyncImage(url: URL(string:     |                                                    |
:              : "/hero.png")) { image in         :                                                    :
:              : image.resizable().scaledToFill() :                                                    :
:              : } placeholder\: { Color.clear    :                                                    :
:              : }` +                             :                                                    :
:              : `.accessibilityLabel("Hero")`    :                                                    :
| Video        | `VideoPlayer(player:             | `Video(url:poster:controls:playsInline:autoPlay:)` |
:              : AVPlayer(url\: URL(string\:      :                                                    :
:              : "...")!))`                       :                                                    :
| Audio        |                                  | `Audio(url:controls:preload:)`                     |
| Web content  | iOS 26 WebKit: `WebView(url:)`,  |                                                    |
:              : or `@State private var page =    :                                                    :
:              : WebPage()` +                     :                                                    :
:              : `WebView(page).onAppear {        :                                                    :
:              : page.load(html\: "...") }`       :                                                    :
| Vector       | `Canvas { context, size in ...   | `Svg { SvgCircle { SvgAnimate(...) } }` for SMIL   |
: drawing      : }` (compiles to SVG);            : animation                                          :
:              : `TimelineView(.animation) {      :                                                    :
:              : timeline in Canvas { ... } }`    :                                                    :
:              : animates it (a periodic drawing  :                                                    :
:              : compiles to SVG `<animate>`)     :                                                    :
| Script-drawn |                                  | `ScriptCanvas(animate:targetFps:onDraw:)`          |
: canvas       :                                  : (JavaScript `onDraw`)                              :
| Data table   | `Table(rows) { TableColumn(...)  | `DataTable { Thead { DataTableRow {                |
:              : }`, `Grid`                       : TableHeader(...) } } }`                            :
| Button       | `.borderedProminent`,            | `.outline`, `.ghost`, `.destructive`; `.primary` / |
: variants     : `.bordered`, `.borderless`       : `.secondary` so a style can follow state (`isOn ?  :
:              :                                  : .primary \: .outline`)                             :
| Wrapping row |                                  | `FlowLayout(spacing:)`                             |
| Named        | `String(localized: "key")`       | `String(localized: "key", values: ["name":         |
: message      :                                  : user])`, `String(localized\: "key", count\: n)`    :
: arguments    :                                  :                                                    :

A property wrapper's arguments can't read the view's other properties, so an
`@AetherEntity` whose id follows state names it by key path:
`@AetherEntity("product", id: \ProductScreen.productId)` with
`var productId: String { selectedId.isEmpty ? "item_1" : selectedId }`.
