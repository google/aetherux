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
title: "Embed in Web"
sidebar_title: "Web"
description: "Serve and embed Aether surfaces on the web, trim the modular web runtime, configure CORS for untrusted sandbox scripts, and publish MCP Apps."
layout: "default"
---

Embed Aether screens and live [A2UI](a2ui) surfaces inside existing React, Vue,
or plain HTML pages using semantic HTML and surgical Direct-DOM updates—with no
virtual DOM or multi-megabyte Wasm canvas. You can also publish any Aether
route as a self-contained MCP App (`ui://`).

## Before you begin

Target Chrome 90, Safari 14, Firefox 88, or Edge 90 (or later).

## Embed in an existing web app

> **Status:** A standalone `<aether-host>` Web Component npm package is planned,
> and `@aetherux/react` is **not** published. Today, `aether build` emits
> self-contained SSR HTML pages plus the modular `aether.js` runtime and
> `sandbox_runner.js` — embed the served route in an `<iframe>` from any React,
> Vue, Angular, or plain HTML host page, or expose the route as an MCP App
> (`export const mcpApp = { uri: "ui://..." }`).

```html
<!-- Serve your `aether build` output at https://sdui.example.com -->
<iframe
  src="https://sdui.example.com/pricing-cards"
  title="Pricing"
  style="width: 100%; border: 0; min-height: 480px"
></iframe>
```

If a route is **untrusted** (omitted from `sandbox.trusted_routes`), Aether
loads its `.sandbox.js` handler module via `import()` from inside an opaque
(`null`-origin) sandboxed iframe. Your static host or reverse proxy must serve
`/_aether/scripts/routes/*.sandbox.js` with `Access-Control-Allow-Origin: *` (see
[Deploy to CDN and static hosts](production#content-security-policy-on-static-hosts)).

## Trim the modular web runtime

An app with no `web.plugins` entry ships only the core declarative runtime
(under `8 kB` gzipped). Adding `range_patching` keeps the bundle under `18 kB`,
a standard SPA (`spa`, `state`, and `range_patching`) stays under `40 kB`, and
enabling every optional plugin stays under `100 kB`. Configure plugins in
`aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    },
    "custom_plugins": ["./web/plugins/telemetry.ts"]
  }
}
```

| Value | Meaning |
| :--- | :--- |
| `true` | Uses the plugin's default mode: bundled into the main runtime or emitted as a lazy chunk. |
| `"bundle"` | Bundles the plugin into the main runtime (for plugins supporting both modes, such as `i18n` and `sandbox`). |
| `"lazy"`, `"eager"`, or `"idle"` | Emits a lazy chunk preloaded per route, preloaded on every page, or loaded on demand. |
| `false` | Excludes the plugin. |
| `{"load": ..., "preload": ..., "imports": {...}}` | Full configuration object with custom import-map entries. |

The build enables transitive dependencies automatically (`sandbox` for untrusted
routes, `grpc` for gRPC endpoints, `sse` in development builds) and fails
upfront on unknown plugin names or routes referencing disabled features.

## Configure asset delivery and web-only styles

Set `framework_styles.inline` and `framework_scripts.inline` in
`aether_app_config.json` to control how SSR and SSG pages deliver assets:

| Mode | Cold visit | Warm visit | Use case |
| :--- | :--- | :--- | :--- |
| `"cold"` *(default)* | Inlined with preload hints | Linked external assets | Fast first paint with browser caching |
| `"always"` | Inlined | Inlined | Self-contained offline HTML or embedded views |
| `"never"` | External assets | External assets | CDN deployments keeping HTML minimal |

*   **CSS layers**: Toggle individual layers (`color_scheme`, `reset`, `tokens`,
    `base`, `components`, and `docs`) under `framework_styles`.
*   **Web-only CSS (`.web.css`)**: Place browser-specific rules (such as
    `::before`, `::after`, or `@media print`) in a sibling `.web.css` file (for
    example, `src/styles/theme.web.css`). Native builds ignore `.web.css` files.
*   **Companion script hook**: Listen for `window.addEventListener("aether:init-complete", ...)`
    when a classic `<script src>` needs to run after hydration.

### Match motion to the host platform

Spring transitions (`SpringSpec` presets such as the platform default, snappy,
and bouncy) use Material 3 springs on Android and SwiftUI springs on iOS. On the
web, `web.platform_style` picks the family:

```json
{
  "web": {
    "platform_style": "auto"
  }
}
```

*   **`"auto"`** *(default)*: Follows the visitor's OS before first paint. It
    picks the SwiftUI springs on iOS, iPadOS, and macOS, and the Material 3
    springs everywhere else. Pages without scripting use Material 3.
*   **`"material"`** or **`"apple"`**: Uses one family on every device.

The setting changes motion only. Aether-drawn controls keep their look, and
browser-drawn pickers are never restyled. The active family is on `<html>` as
`data-ae-platform-style` (`material` or `apple`).

### Author a custom runtime plugin

Call `registerPlugin()` to add custom telemetry, headers, or middleware via
`web.custom_plugins`. Attach DOM listeners inside `init(ctx)` to `ctx.root`:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",
  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) console.log(`[Telemetry] Click on ${target.getAttribute("data-ve-id")}`);
    });
  },
  getHeaders() {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

`PluginContext` provides `root` (`HTMLElement`), `state` (`Aether.state` proxy),
`evalExpr`, `executeAction`, instrumented `fetch`, and `updateTextNode`.

## Publish a screen as an MCP App

Any Aether route can publish as an
[MCP App](https://github.com/modelcontextprotocol/ext-apps) (`ui://` resource
with MIME type `text/html;profile=mcp-app`) by exporting `mcpApp`:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

The build outputs a single-file inlined HTML document
(`dist/_aether/mcp_apps/<route>.mcp_app.html`) with script-hash CSP headers and
a `dist/_aether/mcp_apps/manifest.json` file for your MCP server's
`resources/read` and `tool_meta` handlers.

Inside an MCP App frame, the `mcp_app_guest` bridge synchronizes host
notifications into `mcp.input`, `mcp.isStreaming`, `mcp.result`,
`mcp.cancelled`, and `mcp.hostContext`, and exposes `Aether.mcpApp` methods
(`callTool`, `sendMessage`, `updateModelContext`, `requestDisplayMode`,
`openLink`, and `onTeardown`) over strict `window.parent` origin checks.

## Isolate untrusted scripts

Untrusted web routes run scripts inside a `null`-origin sandboxed `<iframe>`
(`sandbox="allow-scripts"`) that blocks direct DOM, cookie, and
`localStorage` access. Scripts communicate over structured `postMessage` RPCs
confined to `sandbox.*` state keys, relative navigation, and rate-limited
non-sensitive device actions. Declare first-party routes under
`sandbox.trusted_routes` in the `aether_app_config.json` file.

## Troubleshoot

*   **Unified web logs**: During development, client 404s, HTTP `4xx` and `5xx`
    fetch responses, and uncaught exceptions stream to the Studio **Console**
    tab and `aether logs --source web`.
*   **Missing lifecycle hooks (`AE2113`)**: Ensure `web.plugins.hooks` is set
    to `true` or `"bundle"` when screens use lifecycle scopes.

## What's next

*   Stream live model-generated UI in [Stream live A2UI surfaces](a2ui).
*   Build and host a standalone SSR or SSG web app in
    [Create and preview an app](multiplatform_apps) and
    [Deploy to production](production).
