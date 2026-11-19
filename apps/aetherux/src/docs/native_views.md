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
title: "Native views"
layout: "default"
---

Aether lets you embed platform-native views (such as maps, camera feeds, Lottie
animations, 3D scenes, or existing Jetpack Compose, SwiftUI, React/Web, and
Flutter widgets) inside cross-platform layouts with typed props and automatic
fallback rendering.

## Custom components vs. native views

Aether supports three ways to extend your component library:

*   **Custom components (`src/components/`)**: Built by composing Aether
    primitives (`Column`, `Row`, `VStack`, `HStack`, `Box`, `Text`, `Button`) in
    Compose, SwiftUI, JSX, or Flutter. They require no platform-specific host
    code and render across Android, iOS, Web, and Flutter.
*   **Native view packages (`src/native_views/` or `@aether/*`)**: Components
    backed by platform-specific implementations in Jetpack Compose, SwiftUI, Web
    custom elements or React components, and Flutter, paired with a manifest
    (`aether_native_view.json`) and fallback UI.
*   **Host-registered components**: Custom elements registered directly in the
    client application's custom component registry (for example, `<my-chart />`
    or `<NativeView type="Chart" />`). Importing a relative path that does not
    exist on disk emits diagnostic error `AE1062` (recovering as a host-rendered
    custom component only in Permissive Mode).

## Directory structure

Local native view packages live in `src/native_views/<ViewName>/`:

```text
src/native_views/NativeMapView/
├── aether_native_view.json  # Package manifest, typed props, and events
├── android/                 # Jetpack Compose implementation
├── ios/                     # SwiftUI implementation
├── web/                     # Web custom element or React module
├── flutter/                 # Flutter implementation (optional)
└── fallback.tsx             # Default Aether fallback component
```

## Declare a native view in a route

Once a native view package is configured in your project, you can use it in
Compose, SwiftUI, JSX, or Flutter with compile-time prop checking:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp

@Composable
fun StoreLocatorScreen() {
  NativeMapView(
    latitude = 37.7749,
    longitude = -122.4194,
    zoom = 14.0,
    modifier = Modifier.height(300.dp).clip(RoundedCornerShape(12.dp))
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Store Locator")
struct StoreLocatorScreen: View {
  var body: some View {
    NativeMapView(
      latitude: "37.7749",
      longitude: "-122.4194",
      zoom: "14"
    )
    .frame(height: 300)
    .cornerRadius(12)
  }
}
```

=== "JSX"

```tsx
import { NativeMapView } from "@aether/maps";

export default function StoreLocatorScreen() {
  return (
    <NativeMapView
      latitude={37.7749}
      longitude={-122.4194}
      zoom={14}
      style={{
        height: 300,
        borderRadius: 12,
      }}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';

class StoreLocatorScreen extends StatelessWidget {
  const StoreLocatorScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(12),
      child: SizedBox(
        height: 300,
        child: const NativeMapView(
          latitude: 37.7749,
          longitude: -122.4194,
          zoom: 14,
        ),
      ),
    );
  }
}
```

## Packages and client versioning

Every native view is a versioned package. Local folders under `src/native_views/` resolve as `local/<Folder>` (`1.0.0`), while official first-party packages such as `@aether/lottie` and `@aether/three-live` are referenced by package name. Declare the native view packages your app uses in `aether_app_config.json` alongside your current `client_version`:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^1.0",
    "./src/native_views/CustomCard": {}
  }
}
```

If you omit `native_views`, Aether includes every folder under `src/native_views/`.

`client_versions.json` records which native view package major versions each released client binary linked:

```json
{
  "android": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "ios": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "web": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1, "local/CustomCard": 1 } } } }
}
```

When you run `bin/aether build`, the build pipeline performs the following steps:

1. Resolves all configured native view packages and writes `aether.lock.json`.
2. Records the entry for `client_version` in `client_versions.json` if it doesn't exist yet. If the entry already exists and the linked package major versions changed, the build fails and prompts you to increment `client_version` so previously released mobile binaries remain compatible.
3. Generates `aether_native_views.d.ts` (for TypeScript and JSX) and `aether_native_views.kt` (for Kotlin) from each package's manifest, enforcing prop types (`AE1066`) and flagging undeclared props (`AE1049`) at compile time.
4. Generates `NativeViewsRegistry.kt` and `NativeViewsRegistry.swift` for the mobile client harnesses and embeds the client version sent in the `X-Aether-Client-Version` request header.
5.  On the server, if a requesting client's `X-Aether-Client-Version` doesn't
    include a native view package used on a route, the server automatically
    replaces that native view with its fallback before sending the layout
    response.

## Official first-party packages

Aether includes official first-party native view packages:

* **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: Renders Bodymovin JSON (`.json`) and `dotLottie` (`.lottie`) vector animations across Android (`lottie-compose`), iOS (`lottie-ios`), the web (`lottie-web`), and Flutter (`lottie`).
* **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**: Renders interactive 3D scenes and GLB/glTF assets across Android (Filament), iOS (RealityKit), and Web (`<three-live>` WebGL2/WebXR).
*   **`@aether/mermaid-live` (`<MermaidLive>` / `MermaidLive()`)**: Renders
    Mermaid-compatible diagrams across Android, iOS, Web, and Flutter via the
    standalone Mermaid-Live engine.

Refer to the upstream library documentation and the wrapper packages in
`native_views/lottie/`, `native_views/three-live/`, and
`native_views/mermaid-live/` (including their `aether_native_view.json`
manifests) for the complete list of supported properties, events, and platform
settings.

\=== "Compose"

```kotlin
import androidx.compose.runtime.Composable
import coil3.compose.AsyncImage
import com.google.aetherux.Lottie

@Composable
fun CelebrationBanner() {
  Lottie(
    url = "/assets/confetti.lottie",
    playbackState = "playing",
    loop = true,
    fallback = {
      AsyncImage(model = "/assets/confetti_poster.png", contentDescription = "Celebration confetti")
    },
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct CelebrationBanner: View {
  var body: some View {
    Lottie(
      url: "/assets/confetti.lottie",
      playbackState: "playing",
      loop: true,
      fallback: {
        AsyncImage(url: URL(string: "/assets/confetti_poster.png"))
          .accessibilityLabel("Celebration confetti")
      }
    )
  }
}
```

\=== "JSX"

```tsx
import { Lottie } from "@aether/lottie";

export default function CelebrationBanner() {
  return (
    <Lottie
      url="/assets/confetti.lottie"
      playbackState="playing"
      loop
      fallback={<img src="/assets/confetti_poster.png" alt="Celebration confetti" />}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:lottie/lottie.dart';

class CelebrationBanner extends StatelessWidget {
  const CelebrationBanner({super.key});

  @override
  Widget build(BuildContext context) {
    return Lottie.network(
      '/assets/confetti.lottie',
      repeat: true,
      errorBuilder: (context, error, stackTrace) => Image.network(
        '/assets/confetti_poster.png',
        semanticLabel: 'Celebration confetti',
      ),
    );
  }
}
```

## Author a native view package

A complete native view package directory contains the following files:

*   `aether_native_view.json`: Package manifest declaring `name`, `version`,
    `contract` (`"^3"`), `component`, `props`, `types`, `events`, `playback`,
    `security`, and platform blocks (`android`, `ios`, `web`, `flutter`).
*   `android/<View>.kt`, `ios/<View>.swift`, and `flutter/<view>.dart`: Platform
    implementations that register the component with
    `NativeViews.register("<Component>", allowUntrusted = ...)`.
* `web/web.html` and `web/<view>.mjs`: Web custom element or React component module.
*   `fallback.tsx`: The package's Aether implementation for platforms it doesn't
    implement natively.

### Android registration

On Android, a native view package registers its Jetpack Compose implementation with `NativeViews.register`:

<!-- snippet: host
@androidx.compose.runtime.Composable
fun GoogleMapView(latitude: Double, longitude: Double, modifier: androidx.compose.ui.Modifier) {}
-->

```kotlin
package com.google.aetherux.views.maps

import com.google.aetherux.render.NativeViews

fun registerNativeMapView() {
  NativeViews.register("NativeMapView", allowUntrusted = true) { modifier ->
    val lat = props.number("latitude") ?: 37.4220
    val lng = props.number("longitude") ?: -122.0841
    GoogleMapView(latitude = lat, longitude = lng, modifier = modifier)
  }
}
```

Inside the registration block:

* `props` reads the node's properties using typed accessors (`string`, `number`, `boolean`, `list`, `obj`) and automatically recomposes when reactive bindings update.
* `dispatch("onMarkerClick", "id" to markerId)` triggers the node's declared event handlers with `$event` payload fields.
*   `Fallback(modifier)` renders the node's `fallback`.

iOS provides the matching `NativeViews.register("NativeMapView") { scope in ... }` API in SwiftUI.

### Fallback

A native view's `fallback` prop is its per-instance fallback UI. A native view
takes no children: its package can't interpret Aether nodes, so children are a
compile error (`AE1104`). The fallback renders automatically when a client
binary doesn't include the package, on untrusted routes when the package
disallows untrusted execution, and during initial server-rendered HTML paint on
the web:

<!-- snippet: expr
import { Lottie } from "@aether/lottie";
---
-->

```jsx
<Lottie
  url="https://example.com/heart.json"
  playbackState="playing"
  fallback={<Image src="/heart_poster.png" alt="Heart illustration" />}
/>
```

## React native views on the web

On the web, you can mount existing React components and third-party widget libraries inside Aether native views using the `react_bridge` plugin. When a route includes a native view backed by a `web.mjs` or `web.js` React module, Aether renders the fallback during SSR and mounts the React component on the client with `createRoot`.

### Authoring models

You can author web React native views using three patterns depending on how tightly the component integrates with Aether state:

#### Model 1: Standard React component (recommended for reuse)

Write a standard React component that receives props and event callbacks directly:

<!-- snippet: host -->

```jsx
// src/native_views/CustomCard/web.mjs
import React from "react";

export default function CustomCard({ title = "Featured Item", count = 0, onClick }) {
  return (
    <div className="custom-card" onClick={onClick}>
      <h3>{title}</h3>
      <span>Count: {count}</span>
    </div>
  );
}
```

Aether automatically passes reactive prop updates and wires event callbacks (`onClick`, `onTap`, and custom events declared in `aether_native_view.json`). This lets you share components directly with existing React apps or Storybook without adding Aether-specific imports.

#### Model 2: Aether React bridge hooks

When a React component needs to subscribe to shared screen state keys or dispatch actions directly, import `useAetherState` and `useAetherAction` from `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items, setItems] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

#### Model 3: Injected runtime props

Every mounted React native view also receives `state` and `Aether` in its props object for lightweight integration without importing `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/MetricCard/web.mjs
import React from "react";

export default function MetricCard({ title, state, Aether }) {
  return (
    <div className="metric-card" onClick={() => Aether?.executeAction("refreshMetrics")}>
      <span>{title}</span>: <strong>{state?.metricValue ?? "N/A"}</strong>
    </div>
  );
}
```

## Import map and SSR preloading

To use React native views on the web, configure the `react_bridge` plugin in `aether_app_config.json` and map the `react` and `react-dom/client` module specifiers to your preferred CDN or self-hosted bundle paths:

=== "CDN"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "https://esm.sh/react@19",
          "react-dom/client": "https://esm.sh/react-dom@19/client"
        }
      }
    }
  }
}
```

=== "Self-hosted"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "/vendor/react.19.0.0.js",
          "react-dom/client": "/vendor/react-dom.19.0.0.client.js"
        }
      }
    }
  }
}
```

Any external origin listed in `imports` is automatically added to the page's Content Security Policy `script-src` directive; self-hosting the bundles keeps `script-src` restricted to `'self'`.

### SSR preload modes

The `preload` setting controls when the server emits `<link rel="modulepreload">` tags for the plugin and its mapped modules:

| Mode | Behavior |
| :--- | :--- |
| **`"auto"`** *(default)* | Emits `modulepreload` links only on routes that contain a native view, including each active native view's `web.js` bundle. |
| **`"eager"`** | Emits `modulepreload` links on every route. |
| **`"never"`** | Omits `modulepreload` links and loads modules on demand when a native view mounts. |

On a route containing a native view with the CDN configuration above, the server emits the following import map and preload links in `<head>`:

```html
<script type="importmap">
{
  "imports": {
    "aether/plugins/react_bridge": "/_aether/scripts/plugins/react_bridge.<hash>.js",
    "react": "https://esm.sh/react@19",
    "react-dom/client": "https://esm.sh/react-dom@19/client"
  }
}
</script>
<link rel="modulepreload" href="/_aether/scripts/plugins/react_bridge.<hash>.js">
<link rel="modulepreload" href="https://esm.sh/react@19">
<link rel="modulepreload" href="https://esm.sh/react-dom@19/client">
<link rel="modulepreload" href="/_aether/native_views/ThreeLive/web.js">
```
