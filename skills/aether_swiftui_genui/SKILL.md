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
name: aether_swiftui_genui
description: Generates idiomatic, layout-verified Aether SwiftUI (.swift) screens from functional prompts using View structs, @State/@Binding/@AppStorage/@SceneStorage, ForEach, Canvas, and postfix modifiers.
---

# Aether SwiftUI — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether SwiftUI (`.swift`) screen or component
from a functional prompt.

## Core Rules

1.  **Entrypoint, State & Subviews**:
    -   Import `SwiftUI` and define the screen as `struct Component: View` with
        `var body: some View`. Child `View` structs (including `@Binding` props
        and `() -> Void` action closures), `@ViewBuilder func` helpers, helper
        methods (`guard let`, `switch` with range patterns), `struct` models
        (`Identifiable`), and `enum` types are all supported.
    -   Declare screen state with `@State private var count = 0`, session state
        with `@SceneStorage("draft") private var draft = ""`, persistent state
        with `@AppStorage("items") private var items: [String] = []`, and focus
        state with `@FocusState private var isFocused: Bool`.
    -   Direct mutations on `@State` scalars, structs (`profile.name = "Z"`),
        arrays (`scores[i] += 1`, `items.append(...)`, `items.removeAll(...)`),
        sets (`tags.insert("x")`), and projected bindings
        (`ForEach($todos) { $todo in Toggle(todo.title, isOn: $todo.done) }`)
        all lower automatically to immutable reactive state updates.
    -   Do **not** import `AppKit`, `Combine`, or use `FileManager`,
        `UserDefaults`, or `Thread.sleep` (`AE2002`).
2.  **`@ViewBuilder` Structure, Collections & Responsive Layouts**:
    -   Use idiomatic SwiftUI layout and container views
        (`VStack(alignment: .leading, spacing: 12)`, `HStack(spacing: 8)`,
        `ZStack`, `ScrollView`, `LazyVStack`, `LazyHStack`, `LazyVGrid`, `List`,
        `Section`, `NavigationStack`, `TabView`, `DisclosureGroup`, `Table` /
        `TableColumn`, `Spacer()`, `Divider()`).
    -   Inside `@ViewBuilder` bodies, use local `let` bindings (including tuple
        destructuring), `if` / `else if` / `else`, `switch`, and
        `ForEach(items) { item in ... }` or
        `ForEach(0..<count, id: \.self) { i in ... }`.
    -   For responsive viewports, use
        `GeometryReader { geo in let isWide = geo.size.width >= 600 ... }` to
        switch between horizontal `HStack` and vertical `VStack` layouts
        (`@Environment(\.horizontalSizeClass)` does not lower).
3.  **Controls, Postfix Modifiers & Inside-Out Ordering**:
    -   Remember SwiftUI's inside-out modifier order: `.padding(16)` *before*
        `.background(...)` and `.clipShape(RoundedRectangle(cornerRadius: 12))`
        pads inside the card; `.padding(...)` *after* `.background(...)` acts as
        outer margin.
    -   Bind controls with `$state` (`TextField("Label", text: $text)`,
        `SecureField("Password", text: $password)`,
        `Toggle("Alerts", isOn: $enabled)`, `Slider(value: $val, in: 0...100)`,
        `Picker("Plan", selection: $plan) { ... }`,
        `.searchable(text: $query)`), and use `ProgressView`, `Gauge`,
        `Image(systemName: "...")`, `Label("...", systemImage: "...")`,
        `Canvas { context, size in ... }`, `Text("a").bold() + Text("b")`,
        `Text("\(val, specifier: "%.2f")")`, and `.formatted(...)`.
    -   **Stock first, Aether by name**: every screen must type-check in Xcode
        against `compilers/swiftui/lib/AetherSwiftDSL.swift`. Use stock
        `AsyncImage(url: URL(string: "..."))` + `.accessibilityLabel("...")`
        (never `alt:`), `VideoPlayer(player: AVPlayer(url: ...))`, and iOS 26
        `WebView(page)` + `page.load(html:)` (`import WebKit`). Aether-only
        views have their own names: `Video(url:poster:)`, `Audio(url:)`,
        `ScriptCanvas(onDraw:)`, `Svg { SvgCircle { SvgAnimate } }`, `DataTable`
        / `DataTableRow` (column widths: `ColGroup { Col(width: "30%") }`),
        `FlowLayout`, `Suspense`, `LazyView`. Animate a stock `Canvas` with
        `TimelineView(.animation) { timeline in Canvas { ... } }`. Never add
        arguments to or overload a stock type (`Circle(cx:)`, `Canvas(onDraw:)`,
        `VideoPlayer(poster:)`, `.frame(width: "30%")`).
    -   **Motion**: `.animation(.smooth, value: state)` (or `.snappy`,
        `.bouncy`, `.spring(response:dampingFraction:)`,
        `.easeInOut(duration:)`)
        animates the `opacity`, `scaleEffect`, `rotationEffect`, `offset`, and
        `background` modifiers on that view;
        `.transition(.opacity | .scale | .move(edge:) | .asymmetric(...))` on a
        view inside `if` lowers to mount/unmount tracks. Prefer `.smooth` /
        `.animation(.default, ...)` for platform-native motion. `withAnimation`
        blocks warn with `AE2002`; use `.animation(_:value:)` instead.
    -   **Gestures**: `MagnifyGesture().onChanged { scale = min(max(
        $0.magnification, 0.5), 4) }`, `RotateGesture().onChanged { angle =
        $0.rotation.degrees }`, and `DragGesture().onChanged { offsetX =
        $0.translation.width }` bind pinch, rotation, and drag. For carousels
        add `.dragBounds(minX:maxX:)`, `.snapPoints(x: [...], indexKey:
        "page")`, and optionally `.releaseSpring(.snappy)`. A gesture's
        `.onEnded` runs once as `onPinchEnd` / `onRotateEnd`.
    -   **Scroll-linked headers**: `.onScrollGeometryChange(for: Double.self)
        { $0.contentOffset.y } action: { _, y in offset = y }` on the
        `ScrollView`; read `offset` only in `.opacity` / `.scaleEffect` /
        `.offset` (layout or text that reads it is `AE1106`).
    -   **Scroll transitions**: `.scrollTransition { content, phase in
        content.opacity(phase.isIdentity ? 1 : 0.3).scaleEffect(phase.isIdentity
        ? 1 : 0.75) }` (or `.offset(y: phase.value * 20)`) lowers on every
        platform; other effects or forms are `AE1109`.
    -   **Large titles**: `NavigationStack { ScrollView { ... }
        .navigationTitle("Inbox").toolbar { ToolbarItem(placement: .navigationBarLeading) { ... }; ... } }`
        is a collapsing header on every platform (using native iOS
        `.navigationTitle` + `.toolbar` on iOS when the title is plain text);
        `.navigationBarTitleDisplayMode(.inline)` keeps a small bar that never
        collapses.
    -   **Bottom-sheet detents**: `.sheet(isPresented: $open) { ...
        .presentationDetents([.fraction(0.3), .medium, .large])
        .presentationDragIndicator(.visible) }` lowers directly to multi-detent
        bottom sheets across every platform (omit `.presentationDragIndicator`
        for the platform default).
    -   **Icons & Custom Brand SVGs (`AE1102` / `AE1103`)**:
        `Image(systemName: "...")` and `Label("...", systemImage: "...")`
        support the cross-platform SF Symbol catalog (native SF Symbols on iOS,
        styled Material Symbols on Android, Web, and Flutter) as well as any
        Material Symbol via `"material:<name>"` (`AE1102` flags typos with
        suggestions). Custom SVGs registered under `icons.custom.entries` in
        `aether_app_config.json` render as scalable vectors via
        `Image("<name>")` (or `Label("...", image: "<name>")`). Ternary,
        `switch`, and static dictionary icon lookups resolve at compile time;
        unbounded runtime icon strings emit `AE1103` unless listed in
        `icons.material.include`.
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
        narrow widths on short badges (`AE6105`), and prefer `ScrollView` with
        flexible `.frame(minHeight:)` (or intrinsic sizing) instead of rigid
        fixed `.frame(height:)` on multi-card or chart containers so content
        never clips (`AE6103`) or overlaps siblings (`AE6104`) under larger
        accessibility font scales or compact viewports.
    -   **Keep `GeometryReader` scoped & non-overlapping**: Avoid wrapping an
        entire multi-section dashboard in a single `GeometryReader` when
        intrinsic `VStack`/`HStack` spacing suffices; reserve `GeometryReader`
        for responsive width breakpoints or proportional bar/chart tracks with
        explicit `.frame(height:)`.
    -   **Size proportional bars from the reader, not constants**: A
        `GeometryReader` fills the space its parent offers, so `GeometryReader {
        geo in Capsule().frame(width: geo.size.width * progress) }` (optionally
        clamped: `max(0, min(geo.size.width, geo.size.width * progress))`) is
        that fraction of the track wherever the track ends up. Never hard-code a
        track width (`let trackWidth: CGFloat = 300`) that can be wider than the
        slot the track sits in (`AE6102`).
    -   **Lay out with stacks, not screen coordinates (`AE6104`, `AE6202`)**:
        Build rows and sections from `VStack` / `HStack` / `Spacer()` with
        `spacing:`, `.padding(...)` and
        `.frame(maxWidth: .infinity, alignment: ...)`. Do not place each control
        at absolute coordinates with `.position(x:y:)` or `.offset(x:y:)`:
        `.position` centers the view on that point and claims all the space it
        is offered, and `.offset` moves the drawing without moving the layout,
        so siblings keep their original slots and their frames and tap targets
        overlap.
    -   **Rows that fit a 390pt phone**: Give each of 2-4 equal segments or
        tabs `.frame(maxWidth: .infinity)` (or use
        `Picker(...).pickerStyle(.segmented)`), with compact horizontal padding
        and no fixed `.frame(height:)` smaller than the text. For 4+ pills, use
        `ScrollView(.horizontal) { HStack(spacing: 8) { ... } }` as a
        full-width row. Put 3+ action buttons in a 2-column grid rather than
        one row.
    -   **Semantic controls**: Use `Toggle("Wi-Fi", isOn: $wifi)` for labeled
        switches and checkboxes (one accessible control with its label, not an
        `HStack` of `Text` and an unlabeled toggle), plus `Slider`,
        `ProgressView(value:)`, and `Picker`, rather than drawing them from
        shapes and SF Symbols.
    -   **Clear interactive labels**: Provide clear visible button labels or
        `.accessibilityLabel("...")` on icon-only controls so users and
        interactive test scripts can target every control unambiguously.
