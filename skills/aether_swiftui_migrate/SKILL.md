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
name: aether_swiftui_migrate
description: Migrates existing Apple SwiftUI (.swift) views into Aether SwiftUI (.swift) or transpiles them into Aether JSX (.tsx).
---

# Aether SwiftUI Migration Skill (`aether_swiftui_migrate`)

Use this skill when migrating:

1.  **Apple SwiftUI (`import SwiftUI`) -> Aether SwiftUI (`.swift`)**
2.  **Apple SwiftUI or Aether SwiftUI (`.swift`) -> Aether JSX (`.tsx`)**

## Path A: Standard SwiftUI -> Aether SwiftUI (`.swift`)

1.  **Add `@Screen` Metadata**:
    -   Import `Aether` alongside `SwiftUI` and annotate the root `View` struct
        with `@Screen(title: "...")`.
2.  **Replace Apple-Only Platform Bridges (`AE2002`)**:
    -   Remove `UIKit`, `AppKit`, `Combine`, `UIViewRepresentable`,
        `NSViewRepresentable`, `URLSession`, `FileManager`, and `UserDefaults`
        imports/usages.
    -   Keep `@State`, `@Binding`, `@AppStorage("key")`, and
        `@SceneStorage("key")` as-is — `aether_swift_compiler` lowers them
        directly to reactive `state.*`, `storage.*`, and `session.*` bindings.
    -   Replace `URLSession.shared.data(from:)` with
        `@Query(id: "...", url: "...")` or `Aether.fetch(...)`, and replace
        `NavigationPath` pushes with `NavigationLink(destination: "/route")` or
        `Aether.router.push("/route")`.
3.  **Theme Tokens, Icons & Vector Graphics**:
    -   Use `AetherTheme.colors.*` semantic tokens (or stock
        `Color(red: 0x38 / 255, green: 0xBD / 255, blue: 0xF8 / 255)`),
        `Image(systemName: "...")` SF Symbols, and
        `Canvas { context, size in ... }` with `Path` for custom 2D vector
        graphics.
    -   Keep stock SwiftUI as it is: `AsyncImage(url:)` + `.accessibilityLabel`,
        `VideoPlayer(player:)`, iOS 26 `WebView(url:)` / `WebView(page)` with
        `page.load(html:)`. Replace `UIViewRepresentable` web views with
        `WebView`, and use Aether's `Video(url:poster:)` only where a poster or
        autoplay is needed.

## Path B: SwiftUI (`.swift`) -> Aether JSX (`.tsx`)

To deterministically transpile an Aether SwiftUI file to canonical Aether JSX,
run `swift_compiler` (`swc`) with `--emit-tsx`:

```bash
bazel run //compilers/swiftui:swift_compiler -- --emit-tsx path/to/screen.swift path/to/screen.tsx
```

### SwiftUI-to-JSX Mapping Reference

SwiftUI (`.swift`)                                        | Aether JSX (`.tsx`)
:-------------------------------------------------------- | :------------------
`@Screen(title: "Home") struct HomeScreen: View`          | `<Screen title="Home">` or `export const metadata = { title: 'Home' }`
`@State private var count = 0`                            | `const [count, setCount] = useState(0);`
`@SceneStorage("draft") private var draft = ""`           | `const [draft, setDraft] = useSession('');` (`session.draft`)
`@AppStorage("items") private var items: [Item] = []`     | `const [items, setItems] = useStorage([]);` (`storage.items`)
`VStack(alignment: .leading, spacing: 12) { ... }`        | `<VStack style={{alignItems: 'flex-start', gap: 12}}>...</VStack>`
`HStack(spacing: 8) { ... }`                              | `<HStack style={{gap: 8}}>...</HStack>`
`ZStack { ... }`                                          | `<ZStack>...</ZStack>`
`ForEach(items) { item in ... }`                          | `{items.map((item) => (...))}`
`Button("Save") { fn() }.buttonStyle(.borderedProminent)` | `<Button variant="primary" onClick={fn}>Save</Button>`
`TextField("Email", text: $email)`                        | `<Input placeholder="Email" value={email} onChange={(e) => setEmail(e.target.value)} />`
`Image(systemName: "heart.fill")`                         | `<Icon name="favorite" fill="solid" />`
`Canvas { context, size in ... }`                         | `<svg viewBox="0 0 w h">...</svg>`
`Aether.router.push("/x")`                                | `Aether.router.push('/x')`
