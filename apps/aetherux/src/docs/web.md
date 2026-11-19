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

Aether compiles screens to zero-VDOM semantic HTML, scoped CSS, and surgical DOM
range patches—never shipping a multi-megabyte Wasm canvas to the browser. You
can embed Aether screens inside existing React, Vue, or standard HTML
applications, publish individual screens as self-contained MCP Apps (`ui://`),
or deploy a standalone web application with server-side rendering (SSR) and
static site generation (SSG).

## Embed in React applications

To mount an Aether screen or live [A2UI](a2ui) surface inside an existing React
application, install the web host adapter:

```bash
npm install @aetherux/react
```

Render the `<AetherHost>` component with the target route and initial data props:

<!-- snippet: host -->

```tsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({
  cartId,
  user,
}: {
  cartId: string;
  user: Record<string, unknown>;
}) {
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

You can also embed any Aether screen in standard HTML, Vue, Angular, or
server-rendered templates using the `<aether-host>` custom element:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## Deploy greenfield standalone web applications

For greenfield web applications, Aether serves compiled semantic HTML pages
paired with the modular client runtime (`aether.js`, about 7.5 KB gzipped for
the core):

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

### Pre-render static HTML for SEO

When you run `bin/aether build --mode production`, Aether pre-renders static
HTML files for every route into `dist/`, so search engine crawlers and link
unfurlers receive complete, accessible, semantic HTML without executing
client-side JavaScript.

## Configure asset delivery and inlining

Control how framework stylesheets and runtime scripts are delivered during SSR
and SSG in `aether_app_config.json`:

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

### Choose an inlining strategy

Both `framework_styles.inline` and `framework_scripts.inline` support three
delivery modes, summarized in the following table:

| Strategy       | Cold visit (first | Warm visit         | Recommended use    |
:                : view)             : (subsequent views) : case               :
| :------------- | :---------------- | :----------------- | :----------------- |
| **`"cold"`**   | Inlined into      | Linked as external | Web applications   |
: *(default)*    : initial HTML with : assets (`<link>`   : balancing          :
:                : preload links to  : and `<script       : immediate first    :
:                : warm the HTTP     : src>`)             : paint with browser :
:                : cache             :                    : caching            :
| **`"always"`** | Inlined directly  | Inlined directly   | Self-contained     |
:                : into HTML         : into HTML          : single-file HTML   :
:                :                   :                    : pages (offline     :
:                :                   :                    : docs, previews, or :
:                :                   :                    : embedded webviews) :
| **`"never"`**  | Linked as         | Linked as external | CDN deployments    |
:                : external assets   : assets (`<link>`   : where HTML         :
:                : (`<link>` and     : and `<script       : payloads must stay :
:                : `<script src>`)   : src>`)             : minimal            :

*   **`"cold"` (default)**: Inlines `<style>` in `<head>` and `aether.js` in
    `<script type="module">` on cold start while emitting
    `<link rel="preload" as="style">` and `<link rel="modulepreload">` for the
    content-hashed files so subsequent navigations reuse the browser cache.
*   **`"always"`**: Embeds the framework runtime and stylesheets directly into
    the HTML document on every request with zero external framework asset
    fetches.
*   **`"never"`**: Always references content-hashed external assets under
    `/_aether/styles/` and `/_aether/scripts/`.

### Configure stylesheet layers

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

### Coordinate companion scripts

Classic `<script src>` companion scripts declared through `script_urls` execute during HTML parsing before module scripts run. If a companion script needs to run after Aether finishes hydrating the page, listen for the `aether:init-complete` event:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## Add web-only styles with `.web.css`

Aether apps inherit cross-platform styles compiled from `tokens.json` and global
CSS files. When your web target requires browser-specific CSS rules that don't
apply to native runtimes (such as complex CSS Grid templates, `@media` print
rules, or `::before` and `::after` pseudo-elements), place those rules in a
companion `.web.css` file.

For any stylesheet declared in `aether_app_config.json` (for example,
`styles/theme.css`), Aether bundles the matching `styles/theme.web.css` file
automatically when building for the web:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Android, iOS, Web, and Flutter)
    └── theme.web.css    # Web-only styles
```

Rules in `.web.css` files are included in web builds and ignored during native client compilation.

## Trim the modular web runtime

Every app builds a tailored web runtime from the `web.plugins` map in its
`aether_app_config.json`. An app with no `web.plugins` ships only the core
runtime (about 7.5 KB gzipped); each plugin you enable adds only what your
routes use:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    }
  }
}
```

The following table lists the supported values for each plugin entry:

| Value                          | Meaning                                     |
| :----------------------------- | :------------------------------------------ |
| `true`                         | Uses the plugin's default mode: bundled in  |
:                                : the main runtime, or emitted as a lazy      :
:                                : chunk for plugins that load lazily          :
:                                : (`canvas2d`, `media`, and others).          :
| `"bundle"`                     | Bundles the plugin into the main runtime    |
:                                : (for plugins that support both modes, such  :
:                                : as `i18n` and `sandbox`).                   :
| `"lazy"`, `"eager"`, `"idle"`  | Emits a lazy chunk preloaded by routes that |
:                                : use it, preloaded on every page, or loaded  :
:                                : on demand without preloading.               :
| `false`                        | Excludes the plugin.                        |
| `{"load": ..., "preload": ..., | Full configuration object with custom       |
: "imports"\: {...}}`            : import-map entries.                         :

The build enables required dependencies automatically and logs why:

*   Transitive plugin requirements (for example, `actions` enables
    `range_stream`).
*   `sandbox` whenever the app has a route outside `sandbox.trusted_routes` (it
    stays enabled unless `"trusted_routes": ["*"]`).
*   `grpc` for endpoints with `"web": "grpc"`, and `notifications` when
    `notifications` is enabled.
*   `sse` in development builds for Aether Studio's live updates, even when
    `web.plugins` sets it to `false`. Production builds include `sse` only when
    configured explicitly.

Mounted Markdown (`markdown_mounts`) doesn't require a dedicated plugin—it
compiles to standard screens, and the build checks the plugins used by its
documentation shell (`state`, `forms`, `range_patching`, `overlays`) per route.
Any misconfiguration fails the build upfront with a complete report of unknown
plugin names, invalid load modes, or routes referencing disabled features.

Production builds (`bin/aether build --mode production`, or a Bazel `-c opt`
build) minify scripts, strip `console.*` and `debugger` statements, and emit
gzipped companions under `dist/_aether/scripts/` (`aether.<hash>.js`,
`plugins/<name>.<hash>.js`, and `runtime.json`). Aether Studio serves its own
independent runtime from `/_aether/studio`, and you can ship a read-only Studio
for static hosts by setting `"studio": {"static": true}`.

## Write custom web plugins

Extend the web runtime with custom telemetry, logging, request headers, or state
middleware by registering custom plugins.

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
module (`/_aether/scripts/plugins/<name>.<hash>.js`) and registers
`"aether/plugins/<name>"` in the page's `<script type="importmap">` and
`<link rel="modulepreload">` tags automatically. Built-in plugin names in
`client/web/runtime/plugins.json` are reserved.

### Author a custom plugin

Call `registerPlugin()` to register a plugin object that receives a
`PluginContext` on initialization. Attach DOM observers inside `init(ctx)` to
`ctx.root` rather than assuming `document.body` is populated at module
evaluation time:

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

Any Aether screen can publish as an
[MCP App](https://github.com/modelcontextprotocol/ext-apps) (SEP-1865)—a `ui://`
resource of type `text/html;profile=mcp-app` that an agent host renders in a
sandboxed frame alongside a tool call. Export the resource metadata from your
screen:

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

For every route compiled with an `mcpApp` export, `tools/build_app.py` writes
two artifacts:

*   **`dist/_aether/mcp_apps/<route>.mcp_app.html`**: One self-contained HTML
    document containing the route's server-rendered markup with every
    stylesheet, runtime script, preloaded plugin, and the `mcp_app_guest` bridge
    inlined, plus a strict `<meta>` Content Security Policy with script hashes
    and `mcpApp.csp` origins.
*   **`dist/_aether/mcp_apps/manifest.json`**: A manifest listing each `ui://`
    resource and `tool_meta` block for the MCP server that publishes them:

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

Return the HTML file's contents from `resources/read` with `_meta` attached, and
include `tool_meta` in the `_meta` of each tool that renders the resource. Keep
handlers declarative (or list the route in `sandbox.trusted_routes`) and use
absolute asset URLs listed in `csp.resourceDomains` so the bundle runs cleanly
inside the host's sandbox.

### Communicate with the agent host

The `mcp_app_guest` plugin activates only inside an MCP App frame
(`window.__AE_MCP_APP__ === true` or `?aether_mcp_app=1`), completes the
`ui/initialize` handshake (`2026-01-26`), applies host theme variables, and
synchronizes host notifications into reserved `mcp.*` state keys:

State key         | Set by
:---------------- | :-----------------------------------------------------------
`mcp.input`       | `tool-input-partial` and `tool-input` (the tool's arguments)
`mcp.isStreaming` | `true` while partial tool arguments stream in
`mcp.result`      | `tool-result` (the `CallToolResult` payload)
`mcp.cancelled`   | `tool-cancelled`
`mcp.hostContext` | `ui/initialize` and `host-context-changed`

Call back into the agent host with `Aether.mcpApp` (or declaratively with
`Aether.host('callTool', { name, arguments })`):

```typescript
await Aether.mcpApp.callTool("get_seats", { flightId: "UA123" });
await Aether.mcpApp.sendMessage("Book seat 12A");
await Aether.mcpApp.updateModelContext({ structuredContent: { seat: "12A" } });
await Aether.mcpApp.requestDisplayMode("fullscreen");
await Aether.mcpApp.openLink("https://flights.example/help");
Aether.mcpApp.onTeardown(async () => { /* save drafts */ });
```

The guest bridge verifies `window.parent` origin strictly (never posting to
`"*"`), clones incoming payloads into plain JSON to block prototype pollution,
reports size changes via `ResizeObserver`, and runs `onTeardown` callbacks on
`ui/resource-teardown`.

## Isolate untrusted JavaScript

Aether isolates untrusted scripts across Android, iOS, Web, and Flutter by
default:

*   **Native clients (Android, iOS, and Flutter)**: Dynamic scripts on untrusted
    routes execute inside isolated Boa engine instances with bounded memory and
    recursion limits, without access to host filesystem or OS APIs.
* **Web**: Untrusted scripts run inside an isolated `null`-origin `<iframe>` (`sandbox="allow-scripts"`), preventing direct DOM access, cookie reads, or storage access on the host origin.
*   **Declarative CEL expressions**: Reactive bindings, arithmetic expressions,
    and conditional formatting compile to CEL ASTs that evaluate directly
    without loading the script sandbox.

### Sandbox capability shims

Scripts running inside the sandbox communicate with the host runtime over
structured `postMessage` RPCs under four boundaries:

*   **Reactive state**: State mutations are validated and merged as JSON deltas
    into `sandbox.*` keys.
* **Storage and session**: Sandboxed scripts receive ephemeral, in-memory storage proxies and can't read `window.localStorage` or host cookies.
*   **Navigation**: Sandboxed scripts can trigger relative in-app navigation
    (`Aether.navigate("/route")`), while arbitrary external redirects and
    `javascript:` URLs are blocked.
* **Device APIs**: Non-sensitive actions such as haptics and clipboard writes are rate-limited and length-capped, while sensitive actions such as camera capture and clipboard reads are blocked on untrusted routes.

### Configure trusted routes

Declare your application's trusted first-party routes under
`sandbox.trusted_routes` in `aether_app_config.json` (Markdown `.md` routes
never emit user scripts and are trusted automatically):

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

## Inspect runtime errors and logs

During development, the web runtime captures client-side errors and forwards them to the development server automatically:

* **Missing assets (404s)**: Reports failed asset loads (`<img>`, `<script>`, and `<link>`).
* **Network errors**: Reports HTTP `4xx` and `5xx` responses from `fetch` calls.
* **Uncaught exceptions**: Captures unhandled JavaScript errors and unhandled promise rejections.

Captured events appear in the Studio **Console** tab and can be queried from your terminal using `bin/aether logs`.
