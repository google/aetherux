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
title: "System architecture"
layout: "default"
---

Aether compiles declarative UI source code into a platform-agnostic intermediate
representation (IR) based on Protocol Buffers, which Android, iOS, Web, Windows,
and Flutter clients render natively.

## Authoring dialects

*   **Compose (`--dialect=compose`, default)**: Compiled directly in-process by
    `compilers/kt` (`aether_compose_compiler`) in sub-millisecond pure Rust with
    zero JVM daemon dependency.
*   **SwiftUI (`--dialect=swiftui`)**: Compiled directly in-process by
    `compilers/swift` (`aether_swift_compiler`) in sub-millisecond pure Rust
    with zero Xcode or `swiftc` toolchain dependency.
*   **JSX (`--dialect=jsx`)**: Compiled directly in-process by the Rust
    OXC-based compiler (`compilers/jsx`) with sub-millisecond latency.
*   **Flutter (`--dialect=flutter`)**: Compiled directly in-process by
    `compilers/dart` (`aether_dart_compiler`) for `StatelessWidget` and
    `StatefulWidget` screens with zero Dart VM overhead.
*   **Markdown (`.md`) & A2UI (`.a2ui`)**: Built-in Rust compilers
    (`compilers/md` and `compilers/a2ui`) for documentation portals and live
    agent UI streaming.

## Execution pipeline

The following diagram shows how source files flow through the Aether compiler toolchain to native client runtimes:

```mermaid
flowchart TD
    subgraph Authoring["1. Declarative Source"]
        KT["Compose Routes (src/**/*.kt)"]
        SWIFT["SwiftUI Routes (src/**/*.swift)"]
        JSX["JSX and TSX Routes (src/**/*.tsx)"]
        DART["Flutter Routes (src/**/*.dart)"]
        MD["Markdown Routes (src/**/*.md)"]
        NV["Native View Packages (src/native_views/)"]
        Versions["Client Version Manifest (client_versions.json)"]
    end

    subgraph Toolchain["2. Build and Scaffolder Toolchain"]
        Transcoder["In-Process Rust Compilers (Compose, SwiftUI, JSX, Flutter, Markdown, A2UI)"]
        Scaffolder["Scaffolder and Registry Generator"]
    end

    subgraph IR["3. Structured Layout IR and Bundles"]
        PB["Binary Protocol Buffers (.pb) and SSR HTML"]
        TOK["Design Tokens and Stylesheets"]
        NET["Network Config and Bundled Assets"]
    end

    subgraph Runtimes["4. Native Client Runtimes"]
        AND["Android App (Jetpack Compose + UiViewportCanvas)"]
        IOS["iOS App (SwiftUI + UiViewportCanvas)"]
        WEB["Web Browser (SSR HTML + JS Runtime)"]
        FLT["Flutter App (Flutter Widgets + UiViewportCanvas)"]
    end

    subgraph Persistence["5. Local Storage and Caching"]
        AND_DB["Android SQLite Provider"]
        IOS_DB["AppleStorageProvider (SQLite)"]
        WEB_DB["localStorage and Cache Storage"]
        FLT_DB["Flutter SQLite Provider"]
    end

    KT --> Transcoder
    SWIFT --> Transcoder
    JSX --> Transcoder
    DART --> Transcoder
    MD --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder

    Transcoder --> PB
    Transcoder --> TOK
    Scaffolder --> NET

    PB --> AND
    PB --> IOS
    PB --> WEB
    PB --> FLT
    TOK --> AND
    TOK --> IOS
    TOK --> WEB
    TOK --> FLT

    AND <--> AND_DB
    IOS <--> IOS_DB
    WEB <--> WEB_DB
    FLT <--> FLT_DB
```

## Styling and compilation

Aether compiles style properties and design tokens into native styling models for each target platform:

* **Android**: Translates style attributes into Jetpack Compose `Modifier` chains and typed `MaterialTheme` tokens without runtime CSS parsing.
* **iOS**: Maps style attributes to SwiftUI view modifiers and dynamic `Color` assets without requiring a webview.
* **Web**: Compiles styles and design tokens into scoped CSS classes and CSS custom properties (`var(--...)`).
*   **Flutter**: Maps style attributes and tokens into `RenderFlexLayout` box
    constraints and Flutter `ThemeData` / `TextStyle` objects.

For details on token files and mapping rules, see [Design tokens and theming](theming).

## Expression evaluation and sandboxing

Aether evaluates reactive state bindings and event handlers through a tiered execution model:

* **Declarative ASTs (CEL) and actions**: Reactive state expressions, conditional visibility checks, formatting calls, and state mutations compile into Common Expression Language (CEL) ASTs (`google.api.expr.v1alpha1.Expr`) and declarative `Command` messages embedded in the Protocol Buffer layout. Client runtimes evaluate them directly on the main thread without invoking a JavaScript engine.
* **Embedded Boa engine on native clients (optional)**: When scripting is enabled, complex JavaScript closures and helper functions run inside a memory-bounded Boa engine compiled into the Rust client core crate, isolated from host OS and filesystem APIs.
* **Lean native targets**: When scripting is disabled (`"scripting": false`), native client builds link against the lean core library, removing the JavaScript engine from the compiled app binary.
* **Web iframe sandbox**: On the web, untrusted route scripts run inside an isolated `null`-origin `<iframe>` (`sandbox="allow-scripts"`), communicating with the host page through structured `postMessage` shims.
* **Trusted routes**: `sandbox.trusted_routes` in `aether_app_config.json` lists routes owned by the application. Trusted route scripts run in the host context, whereas untrusted route scripts run only inside the sandbox (and are limited to at most 8 commands per event trigger, enforced by diagnostic `AE1040`).
*   **Routes from other origins**: `sandbox.external_routes` decides whether an
    app opens URLs from origins it does not own in-app. By default
    (`"allow": []`) every foreign URL opens in the system browser. Origins
    listed in `allow` open in-app and run untrusted (`"trust": "untrusted"`).
    Only a developer host (`"app_kind": "dev_host"`, such as the AetherUX app,
    which opens your apps from a QR code or URL the way Expo Go does) may set
    `"trust": "per_origin"`: each origin's own server then decides its routes'
    trust, and the host shows each origin in a session of its own, with its own
    state and persisted storage, its own network identity (cookies, credentials
    and caches; never the host's, nor the host's gRPC channel), no access to the
    host's routes or data, and a prompt before it uses the camera, clipboard
    reads or location. Opening an origin for the first time always asks, even
    from a QR code; the QR code's `?_aether_token=` binds the origin to the dev
    server that printed it. That identity is stable per project and machine, so
    restarting `aether dev` asks nothing, while another server answering at the
    same address is asked about again and inherits nothing, storage included.
    The identity is not a secret and does not authenticate the server. A
    developer host opens apps under development, not deployed ones: an origin it
    admits through `"*"`, `"local_network"` or a host wildcard must answer as an
    `aether dev` server (with its `X-Aether-Token`), or the session is refused
    and nothing of it is remembered. Loopback and origins `allow` names one by
    one are exempt. An open link the system hands the app (a QR code scanned
    with the phone's camera) opens only an origin `allow` admits.
    `"local_network"` in `allow` admits this device and the local network on any
    port: loopback, private IPv4 ranges, the `100.64.0.0/10` range
    Tailscale-style VPNs use, link-local, IPv6 unique-local and `.local` names.
    A developer host distributed through an app store should narrow `allow` to
    `["local_network"]` plus the origins it names: set
    `"store": { "allow": [...] }` inside `external_routes`, and build the store
    release with `bin/aether build --distribution store`, which stamps that list
    into the bundle instead of `allow`. A store build of a developer host that
    still allows `"*"` fails, and a store build never falls back to prebuilt
    bundles. The bundler rejects `per_origin` in any other app, and rejects a
    developer host that declares an authenticated backend (`auth`). Clients read
    this policy only from the bundle the app ships, never from a server.
* **Source root confinement**: Relative imports (`./Card`, `../components/Card`, `../data.json`) resolve within the application's `src/` directory. Any import path that resolves outside the source root is rejected at compile time with diagnostic `AE1061`.

## Runtime and caching

Aether combines offline asset bundling with incremental server updates:

1. **Offline cold start**: Native apps bundle compiled Protocol Buffer layouts in their application assets so the initial screen renders locally on first launch before any network requests complete.
2. **Local persistence**: Client runtimes cache layouts and durable state locally using SQLite on Android, iOS, Windows, and Flutter, and `localStorage` and Cache Storage on the web.
3. **Incremental updates and live streaming**: During both development and production serving, clients can subscribe to Server-Sent Events (SSE) channels and apply incremental state deltas or subtree layout updates in place.
