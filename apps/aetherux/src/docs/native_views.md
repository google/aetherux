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
title: "Register native views"
sidebar_title: "Register native views"
description: "Embed version-gated Jetpack Compose, SwiftUI, React, and Flutter native view packages, plus sandboxed HTML and iframe viewports."
layout: "default"
---

Embed custom platform widgets—such as maps, Lottie animations, 3D scenes, or
existing React components—inside Aether layouts as version-gated native view
packages with automatic fallback on older mobile binaries. For isolated inline
HTML or third-party web widgets, use `<HTML>` or `<iframe>`.

## Packages and `client_versions.json`

Declare official packages (`@aether/lottie`, `@aether/three-live`,
`@aether/mermaid-live`) or local folders (`./src/native_views/<ViewName>`) in
`aether_app_config.json` alongside your active `client_version`:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^2.0",
    "./src/native_views/CustomCard": {}
  }
}
```

`client_versions.json` tracks which native view major versions each released
client binary linked. During `aether build`:

1.  Aether resolves manifests (`aether_native_view.json`), writes
    `aether.lock.json`, and fails if an existing `client_version` changed its
    linked package set (prompting you to bump `client_version`).
2.  Generates typed definitions (`aether_native_views.d.ts` and
    `aether_native_views.kt`) plus `NativeViewsRegistry` bindings.
3.  At request time, if a client's `X-Aether-Client-Version` lacks a package
    used on a route, the server substitutes its `fallback` before replying.

Native view rules and diagnostics:

*   **Static `type` and no children (`AE1091`, `AE1104`)**: `<NativeView>`
    requires a compile-time `type` string (`AE1091`) and takes content through
    typed props and `fallback` rather than child nodes (`AE1104`).
*   **Missing module (`AE1062`)**: Importing a missing relative path fails
    under `parity` and `strict` (`AE1062`).

## Author and register a native view package

A local package under `src/native_views/<ViewName>/` contains
`aether_native_view.json` (`contract: "^3"`, `props`, `events`), platform
implementations (`android/`, `ios/`, `web/`, optional `flutter/`), and
`fallback.tsx`.

On Android, register a Compose implementation with `NativeViews.register`
(SwiftUI uses `NativeViews.register("<Name>") { scope in ... }`):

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

Inside the builder, read reactive properties via `props` (`string`, `number`,
`boolean`, `list`, `obj`), emit declared events via
`dispatch("onMarkerClick", ...)`, or render `Fallback(modifier)`. Always supply
a per-instance `fallback` prop:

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

## Mount React components on the web (`react_bridge`)

On the web, a native view's `web.mjs` can export a standard React component
(receiving props, event callbacks, and optional `{ state, Aether }`) or use
`@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

Configure `web.plugins.react_bridge` in `aether_app_config.json` with CDN or
self-hosted ESM paths (`preload`: `"auto"`, `"eager"`, or `"never"`):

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

Self-hosting `react` and `react-dom/client` keeps the page's CSP `script-src`
restricted to `'self'`.

## Embed sandboxed HTML and iframes

Use `<HTML>` or `<iframe>` (`AndroidView(WebView)` in Compose, `WKWebView` on
iOS, sandboxed `<iframe>` on Web, `WebViewWidget` on Flutter) to display inline
`srcDoc` markup or external `src` documents:

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```tsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

*   **Two-way `postMessage` bridge**: Binding `params` buffers updates until the
    guest frame loads (or posts `{ type: "aether:ready" }`), then sends
    `{ type: "aether:params", params }`. Calling
    `window.parent.postMessage({ type: "aether:message", data }, "*")` inside
    the guest triggers `onMessage` with `$event.data` and `$event.origin`.
*   **Trust-aware sandbox**: Trusted routes (`sandbox.trusted_routes`) default
    to `allow-scripts allow-same-origin allow-forms allow-popups`. On untrusted
    routes, the server strips `allow-same-origin` unconditionally so the frame
    runs in an opaque `null` origin without access to host cookies or DOM.
    Dynamic `src` URLs are checked against `SECURITY_SAFE_URL`, and `srcDoc`
    updates pass through Trusted Types (`AE1064` flags unknown sandbox tokens;
    `AE4001`–`AE4003` flag invalid inline HTML templates).
*   **MCP Apps (`<McpApp>`)**: To embed interactive `ui://` MCP App resources
    over JSON-RPC 2.0 (SEP-1865), use `<McpApp>` instead of `<HTML>`. See
    [Stream live A2UI surfaces](a2ui) and
    [Configure the server](server#mcp-app-embeds).

## Package host functions

A native view package may also declare an optional `host_functions` map in
`aether_native_view.json` so apps call imperative package APIs via
`await Aether.host(id, args)` without writing `src/host_functions/` glue:

```json
{
  "host_functions": {
    "threeLive.readCamera": {
      "description": "Reads camera pose from a mounted <ThreeLive> view.",
      "allowUntrusted": false,
      "platforms": ["web", "android", "ios"],
      "params": {"viewId": {"type": "string"}}
    }
  }
}
```

*   **Namespace & collision rules**: Every ID must begin with `<namespace>.`
    (camelCase of the unscoped package name by default, or
    `host_functions_namespace`). The `aether.*` prefix is reserved, and
    cross-package ID collisions fail the build.
*   **Web needs the `actions` plugin**: Without it, host function calls do
    nothing on web. List it under `web.plugins` in `aether_native_view.json`, and
    apps that use the package get it.
*   **Trusted by default**: `allowUntrusted` defaults to `false`; untrusted
    routes and MCP App guests are rejected with `SecurityError`.
*   **Auto-registration & codegen**: `aether_native_views.d.ts` emits
    `<Component>HostFunctions` and `<Component>HostFunctionId`. Native
    harnesses call optional `register_host_functions` symbols on Android, iOS,
    macOS, and Flutter (`registerAllNativeViewHostFunctions(controller)`) before
    `AppHostFunctions.registerAll` so app overrides win. On Web, full pages
    emit deduplicated `<script src="..." defer>` tags for staged
    `web.host_functions` scripts after the runtime and before
    `src/host_functions/web.ts`, so routes without the view element still
    register package host functions and app overrides win. Older client binaries
    without a function resolve `undefined` without breaking
    `client_versions.json`.
*   **`@aether/three-live` (pinned engine `2.3.1`)**: Auto-registers
    `threeLive.readCamera`, `threeLive.getBounds`, `threeLive.capturePhoto`
    (stores image in `Aether.blobs` / `AetherBlobRegistry`; `options.mimeType`
    applies on Web while Android and iOS encode PNG `image/png`;
    `onPhotoCaptured` also carries optional `blobId`), `threeLive.activateAR`
    (idempotent activation), `threeLive.exportModel` (`"glb"` or `"usdz"`),
    `threeLive.encodeSceneLink`, and `threeLive.decodeSceneLink` (raw DEFLATE +
    unpadded base64url `#s=z:` format with a `128 KiB` encode cap and `256 KiB`
    streaming decode cap). All seven are trusted-only (`allowUntrusted: false`),
    and view lookups are weakly scoped per owning `StateStore`. Under pinned
    `three-live` `v2.3.1`, `cameraControls`, `minCameraOrbit`, and
    `maxCameraOrbit` are reactive on all three platforms, while
    `shadowIntensity` and `shadowSoftness` work on Web only.
    `screenSpaceContactShadows*` props work on Web and Android.

## What's next

*   Invoke typed host callbacks without custom UI in
    [Call host functions](host_functions).
*   Mount `AetherHost` in [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter), or [React Native](react_native).
