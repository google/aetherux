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
title: "Web runtime"
layout: "default"
---

You can deploy Aether as a standalone web application with server-side rendering (SSR) and static site generation (SSG), or embed Aether screens inside existing React, Vue, or standard HTML pages.

## Standalone web applications

In standalone mode, Aether serves compiled HTML pages paired with the client runtime (`aether.js`):

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <link rel="stylesheet" href="/_aether/styles/aether.css">
  <script type="module" src="/_aether/scripts/aether.js"></script>
</head>
<body>
  <div id="aether-root" ae-screen="/home"></div>
</body>
</html>
```

## Embed in React applications

To mount an Aether screen inside an existing React application, install the web host adapter:

```bash
npm install @aetherux/react
```

Render the `<AetherHost>` component with the target route and initial data props:

```jsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({ cartId, user }) {
  return (
    <AetherHost
      route="/checkout-flow"
      serverUrl="https://sdui.example.com"
      data={{ cartId, user }}
      onComplete={(result) => console.log("Order complete:", result)}
    />
  );
}
```

## Embed as a custom element

You can also embed any Aether screen in standard HTML or third-party frameworks using the `<aether-screen>` custom element:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-screen
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-screen>
```

## Static pre-rendering and SEO

When you run `bin/aether build --mode production`, Aether pre-renders static HTML files for every route into `dist/`, so search engine crawlers receive complete, semantic HTML without executing client-side JavaScript.

## Asset delivery and inlining strategies

You can control how framework stylesheets and runtime scripts are delivered during SSR and SSG in `aether_app_config.json`:

```json
{
  "framework_styles": {
    "color_scheme": true,
    "reset": true,
    "tokens": true,
    "base": true,
    "components": true,
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

### Inlining strategies

Both `framework_styles.inline` and `framework_scripts.inline` support three delivery modes:

| Strategy | Cold visit (first view) | Warm visit (subsequent views) | Best for |
| :--- | :--- | :--- | :--- |
| **`"cold"`** *(default)* | Inlined into initial HTML with preload links to warm the HTTP cache | Linked as external assets (`<link>` and `<script src>`) | Standard web applications balancing fast first paint with browser caching |
| **`"always"`** | Inlined directly into HTML | Inlined directly into HTML | Self-contained, single-file HTML pages (offline docs, previews, or embedded webviews) |
| **`"never"`** | Linked as external assets (`<link>` and `<script src>`) | Linked as external assets (`<link>` and `<script src>`) | CDN deployments where HTML payloads should remain minimal |

#### `"cold"` (default)

* **CSS delivery**: Inlines the stylesheet into `<style>` in `<head>` for immediate first paint, and emits `<link rel="preload" as="style">` for `/_aether/styles/aether.<hash>.css` so the browser caches the external file in the background.
* **JavaScript delivery**: Inlines `aether.js` into an inline `<script type="module">` ahead of the route script (`/_aether/scripts/routes/<route>.<hash>.js`), and emits `<link rel="modulepreload">` for `/_aether/scripts/aether.<hash>.js` to warm the HTTP cache.
* **Warm navigation**: On subsequent visits, Aether switches to external `<link rel="stylesheet">` and `<script type="module" src="/_aether/scripts/aether.<hash>.js">` tags so the browser reuses its cached assets.

#### `"always"`

* Embeds the framework runtime and stylesheets directly into the HTML document on every request.
* Requires no external framework CSS or JavaScript requests.

#### `"never"`

* Never embeds framework stylesheets or runtime scripts inline.
* Always references content-hashed assets under `/_aether/styles/` and `/_aether/scripts/`.

### Stylesheet layer configuration

The `framework_styles` object lets you selectively enable or disable built-in CSS layers:

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: Emits system color scheme declarations and `prefers-color-scheme` media rules.

- name: reset
  type: "boolean"
  default: "true"
  description: Emits box-sizing, typography, and viewport reset rules.

- name: tokens
  type: "boolean"
  default: "true"
  description: Emits CSS custom properties generated from `src/styles/tokens.json`.

- name: base
  type: "boolean"
  default: "true"
  description: Emits core container and layout primitive styles.

- name: components
  type: "boolean"
  default: "true"
  description: Emits built-in component and form primitive styles (`button`, `input`, `select`, `dialog`, and others).

- name: docs
  type: 'boolean | "auto"'
  default: '"auto"'
  description: Emits Markdown documentation typography, tables, alerts, and syntax highlighting styles (`"auto"` includes them only when Markdown routes exist; also accepts `true` or `false`).
```

### Companion scripts

Classic `<script src>` companion scripts declared through `script_urls` execute during HTML parsing before module scripts run. If a companion script needs to run after Aether finishes hydrating the page, listen for the `aether:init-complete` event:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## Web-only styles with `.web.css`

Aether apps inherit cross-platform styles compiled from `tokens.json` and global CSS files. When your web target requires browser-specific CSS rules that don't apply to mobile runtimes (such as complex CSS Grid templates, `@media` print rules, or `::before` and `::after` pseudo-elements), place those rules in a companion `.web.css` file.

For any stylesheet declared in `aether_app_config.json` (for example, `styles/theme.css`), Aether automatically bundles the matching `styles/theme.web.css` file when building for the web:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Android, iOS, Web, Windows, Flutter)
    └── theme.web.css    # Web-only styles
```

Rules in `.web.css` files are included in web builds and ignored during native client compilation.

## Custom web plugins

You can extend the web runtime with custom telemetry, logging, request headers, or state middleware by registering plugins.

### Configure custom plugins

List your plugin TypeScript or JavaScript files under `web.custom_plugins` in `aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "route_cache": true,
      "forms": true
    },
    "custom_plugins": [
      "./web/plugins/telemetry.ts"
    ]
  }
}
```

The bundler compiles each entry in `web.custom_plugins` into a standalone ES
module (`/_aether/scripts/plugins/<name>.js` and content-hashed
`/_aether/scripts/plugins/<name>.<hash>.js`) and automatically registers
`"aether/plugins/<name>"` in the page's `<script type="importmap">` and
`<link rel="modulepreload">` tags (`load: "lazy", preload: "eager"` by default,
without needing to duplicate `<name>` under `web.plugins`). Built-in plugin
names in `plugin_order.txt` are reserved and cannot be used as custom plugin
filenames.

### Author a custom plugin

Call `registerPlugin()` (or assign `window.AetherPlugins.<name>`) to register a
plugin object that receives a `PluginContext` on initialization. Because
`<link rel="modulepreload">` scripts are imported asynchronously during runtime
boot, attach DOM observers inside `init(ctx)` to `ctx.root` (or
`document.body ?? document.documentElement`) rather than assuming
`document.body` is already populated at top-level module evaluation time:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",

  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) {
        const veId = target.getAttribute("data-ve-id");
        console.log(`[Telemetry] Click on ${veId}`);
      }
    });
  },

  // Inject custom headers into outgoing Aether fetch requests
  getHeaders(url: string) {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

### `PluginContext` reference

The following table describes the properties and methods available on `PluginContext`:

```props
- name: root
  type: "HTMLElement"
  description: Root DOM element where the Aether screen is mounted.

- name: state
  type: "Record<string, any>"
  description: Reactive state store proxy (`Aether.state`).

- name: evalExpr
  type: "(expr: Expr, ctx?: Record<string, any>) => any"
  description: Evaluates a compiled Aether expression against local or screen state.

- name: executeAction
  type: "(action: Action) => void"
  description: Dispatches a declarative Aether action.

- name: fetch
  type: "(url: string, init?: RequestInit) => Promise<Response>"
  description: Instrumented `fetch` wrapper that applies registered plugin headers and middleware.

- name: updateTextNode
  type: "(node: Node, val: unknown) => void"
  description: Updates a DOM text node's value.
```

## Publish a screen as an MCP App

An Aether screen can be an
[MCP App](https://github.com/modelcontextprotocol/ext-apps) (SEP-1865): a
`ui://` resource of type `text/html;profile=mcp-app` that an agent host renders
in a sandboxed frame next to a tool call. Export the resource's metadata from
the screen:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

### Build output

For every route compiled with an `mcpApp` export, `tools/build_app.py` writes:

*   **`dist/_aether/mcp_apps/<route>.mcp_app.html`**: one self-contained
    document. The route's server-rendered markup, with every stylesheet and
    script inlined (the runtime, the route script, the lazy plugins the page
    preloads, and the `mcp_app_guest` bridge). It sets
    `window.__AE_MCP_APP__ = true` before any module runs, and adds the hashes
    of the scripts it inlined plus `mcpApp.csp.resourceDomains` and
    `mcpApp.csp.baseUriDomains` to the page's `<meta>` Content Security Policy.
    Fetch-only links (icons, preloads, the import map) are removed.
*   **`dist/_aether/mcp_apps/manifest.json`**: one entry per resource, for the
    MCP server that publishes them:

```json
[
  {
    "uri": "ui://flights/seat-map",
    "mimeType": "text/html;profile=mcp-app",
    "path": "flights/seat_map.mcp_app.html",
    "route": "/flights/seat_map",
    "_meta": {
      "ui": {
        "csp": {
          "connectDomains": ["https://api.flights.example"],
          "resourceDomains": [],
          "frameDomains": [],
          "baseUriDomains": []
        },
        "permissions": { "clipboardWrite": {} },
        "prefersBorder": false
      }
    },
    "tool_meta": {
      "ui": { "resourceUri": "ui://flights/seat-map", "visibility": ["model", "app"] }
    },
    "entrypoints": []
  }
]
```

`path` is relative to the manifest. Return the file's text from `resources/read`
with `_meta` as the resource's `_meta`, and put `tool_meta` in the `_meta` of
each tool that renders the resource. `prefersBorder` and `domain` appear only
when the screen sets them.

The bundles are made from the compiled routes. If you run the build steps by
hand, run `python3 tools/build_app.py --app apps/<app> --mcp-apps-only` after
the routes compile.

The build reports a route it can't make self-contained (a referenced file is
missing from `dist/`) and skips it. It also warns about two cases:

*   **Sandboxed handlers.** An untrusted route's script handlers need the Aether
    server's sandbox runner, so they don't run in a bundle. List the route in
    `sandbox.trusted_routes` or keep its handlers declarative.
*   **Root-relative URLs** (`/images/seat.png`). They don't resolve inside the
    host's sandbox. Use absolute URLs and list their origins in
    `csp.resourceDomains`.

### The guest runtime

The `mcp_app_guest` plugin bridges the screen to its host. It's active when
`window.__AE_MCP_APP__` is `true` (inside a frame or a native host webview with
`window.__AE_MCP_NATIVE_HOST__ === true`), or when a framed page is loaded with
`?aether_mcp_app=1`. It's never active in a plain top-level browser page.

1.  **Handshake.** The plugin sends `ui/initialize` with protocol version
    `2026-01-26`. It then applies the host context: the theme (`sys.theme`),
    `styles.variables` as CSS custom properties on `:root` (for example
    `var(--color-text-primary)`), and `styles.css.fonts`. Finally it sends
    `ui/notifications/initialized`.
2.  **State.** Host notifications update the reserved `mcp.*` state keys:

    | State key         | Set by                                         |
    | :---------------- | :--------------------------------------------- |
    | `mcp.input`       | `tool-input-partial`, `tool-input` (the tool's |
    :                   : arguments)                                     :
    | `mcp.isStreaming` | `true` while partial input streams in          |
    | `mcp.result`      | `tool-result` (the `CallToolResult`)           |
    | `mcp.cancelled`   | `tool-cancelled`                               |
    | `mcp.hostContext` | `ui/initialize` and `host-context-changed`     |

3.  **Calls to the host.** `Aether.mcpApp` returns promises that settle with the
    host's reply:

```typescript
await Aether.mcpApp.callTool("get_seats", { flightId: "UA123" }); // tools/call
await Aether.mcpApp.sendMessage("Book seat 12A");                  // ui/message
await Aether.mcpApp.updateModelContext({ structuredContent: { seat: "12A" } });
await Aether.mcpApp.requestDisplayMode("fullscreen");              // resolves {mode}
await Aether.mcpApp.openLink("https://flights.example/help");      // http(s), mailto, tel
Aether.mcpApp.onTeardown(async () => { /* save drafts */ });
```

Declarative handlers can call the host function
`Aether.host('callTool', { name, arguments })` instead. The plugin registers it
unless the app registered its own `callTool`. 4. **Size.** A `ResizeObserver`
sends `ui/notifications/size-changed` whenever the document's size changes, so
the host can fit the frame to the content. 5. **Teardown.** When the host sends
`ui/resource-teardown`, the plugin runs the `onTeardown` callbacks (waiting up
to 3 seconds) and fires an `aether:mcp-app-teardown` event on `window`. Then it
replies and stops.

**Message security.** The guest only exchanges messages with `window.parent`. It
sends them to the parent's own origin (`location.ancestorOrigins[0]`, or else
the referrer's origin), never to `"*"`. It accepts a message only when
`event.source` is the parent and `event.origin` matches that origin. Values from
the host are copied into plain JSON before they reach the state store: prototype
keys, functions, and deep nesting are dropped. If the parent's origin can't be
determined (an opaque-origin host, or a stripped referrer in a browser without
`ancestorOrigins`), the bridge stays off and logs a warning.

## Security and JavaScript sandboxing

Aether isolates untrusted scripts across Android, iOS, Web, Windows, and Flutter by default:

* **Native clients (Android, iOS, Windows, and Flutter)**: Dynamic scripts on untrusted routes execute inside isolated Boa engine instances with bounded memory and recursion limits, without access to host filesystem or OS APIs.
* **Web**: Untrusted scripts run inside an isolated `null`-origin `<iframe>` (`sandbox="allow-scripts"`), preventing direct DOM access, cookie reads, or storage access on the host origin.
* **Declarative CEL expressions**: Standard reactive bindings, arithmetic expressions, and conditional formatting compile to CEL ASTs that evaluate directly without loading the script sandbox.

### Sandbox capability shims

Scripts running inside the sandbox communicate with the host runtime over structured `postMessage` RPCs with the following restrictions:

* **Reactive state**: State mutations are validated and merged as JSON deltas into the host state store.
* **Storage and session**: Sandboxed scripts receive ephemeral, in-memory storage proxies and can't read `window.localStorage` or host cookies.
* **Navigation**: Sandboxed scripts can trigger relative in-app navigation (`Aether.navigate("/route")`), while external redirects and `javascript:` URLs are blocked.
* **Device APIs**: Non-sensitive actions such as haptics and clipboard writes are rate-limited and length-capped, while sensitive actions such as camera capture and clipboard reads are blocked on untrusted routes.

### Configure trusted routes

Declare your application's trusted routes under `sandbox.trusted_routes` in `aether_app_config.json` (Markdown `.md` routes never emit user scripts and are trusted automatically):

```json
{
  "sandbox": {
    "trusted_routes": [
      "index.tsx",
      "studio/*"
    ]
  }
}
```

## Runtime error reporting and logs

During development, the web runtime captures client-side errors and forwards them to the development server automatically:

* **Missing assets (404s)**: Reports failed asset loads (`<img>`, `<script>`, and `<link>`).
* **Network errors**: Reports HTTP `4xx` and `5xx` responses from `fetch` calls.
* **Uncaught exceptions**: Captures unhandled JavaScript errors and unhandled promise rejections.

Captured events appear in the Studio **Console** tab and can be queried from your terminal using `bin/aether logs`.
