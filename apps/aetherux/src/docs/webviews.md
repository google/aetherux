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
title: "Sandboxed HTML and webviews"
layout: "default"
---

`<HTML>` (or `<iframe>`) embeds an isolated web viewport to render inline HTML
snippets, interactive third-party widgets, or external web documents across
Android (`AndroidView(WebView)`), iOS (`WKWebView`), Web (sandboxed `<iframe>`),
and Flutter (`WebViewWidget` / `HtmlElementView`).

For components backed by native Jetpack Compose, SwiftUI, Web custom elements,
and Flutter widgets, see [Native views](native_views).

## Properties

The following table lists the properties supported on `<HTML>` / `<iframe>`:

```props
- name: src
  type: "string"
  description: Remote or relative URL to load inside the sandboxed viewport. Validated against `SECURITY_SAFE_URL`.

- name: "srcDoc / sourceHTML"
  type: "string"
  description: Inline HTML markup string to render inside the sandbox. Supports reactive state bindings.

- name: params
  type: "Record<string, any> | string"
  description: Reactive JSON payload forwarded to the guest frame via `postMessage` (`{ type: "aether:params", params }`) whenever bound state changes.

- name: title
  type: "string"
  default: '"HTML Viewport"'
  description: Accessible title announced by screen readers.

- name: sandbox
  type: "string"
  description: Space-separated iframe sandbox flags (for example, `"allow-scripts allow-forms"`).

- name: onMessage
  type: "(event: { data: any; origin: string }) => void"
  description: Action triggered when the guest frame posts a message (`{ type: "aether:message", data }`) to the host.
```

## Inline HTML and remote URLs

Use `srcDoc` (`WebView.loadDataWithBaseURL` inside `AndroidView` in Compose, or
`WebPage.load(html:)` shown by an iOS 26 WebKit `WebView(page)` in SwiftUI) to
render isolated HTML markup, or `src` (`WebView.loadUrl`, or SwiftUI
`WebView(url:)`) to embed an external URL:

\=== "Compose"

```kotlin
AndroidView(
  factory = { context ->
    WebView(context).apply {
      contentDescription = "Status widget"
      loadDataWithBaseURL(
        null,
        "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
        "text/html",
        "UTF-8",
        null,
      )
    }
  },
  modifier = Modifier.fillMaxWidth().height(120.dp).clip(RoundedCornerShape(8.dp)),
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var page = WebPage()
-->

```swift
// import WebKit; @State private var page = WebPage()
WebView(page)
  .accessibilityLabel("Status widget")
  .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
  .clipShape(RoundedRectangle(cornerRadius: 8))
  .onAppear {
    page.load(
      html: "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
    )
  }
```

=== "JSX"

```jsx
<HTML
  title="Status widget"
  srcDoc="<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
  style={{ width: "100%", height: 120, borderRadius: 8 }}
/>
```

\=== "Flutter"

```dart
// package:webview_flutter/webview_flutter.dart
Semantics(
  label: 'Status widget',
  child: ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: SizedBox(
      height: 120,
      child: WebViewWidget(
        controller: WebViewController()
          ..loadHtmlString(
            "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
          ),
      ),
    ),
  ),
)
```

## Host-to-guest messaging (`params` and `onMessage`)

Aether's `iframe` runtime plugin manages bidirectional `postMessage` communication between the host screen and the embedded frame:

1. **Host → Guest (`params`)**: When you bind `params` on `<HTML>` or `<iframe>`, the runtime buffers updates until the guest frame finishes loading (or posts `{ type: "aether:ready" }`) and then sends `{ type: "aether:params", params }` to the frame's `window` whenever the serialized JSON changes.
2. **Guest → Host (`onMessage`)**: When code inside the guest frame calls `window.parent.postMessage({ type: "aether:message", data: payload }, "*")`, Aether dispatches the `onMessage` action on the owning `<HTML>` / `<iframe>` element with `$event.data` and `$event.origin`.

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```jsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

## Trust-aware sandbox security

Aether enforces strict origin and script isolation on embedded webviews:

* **Trusted routes**: Routes listed in `sandbox.trusted_routes` in `aether_app_config.json` default to `sandbox="allow-scripts allow-same-origin allow-forms allow-popups"`, and honor custom `sandbox` flag strings.
* **Untrusted routes**: On untrusted routes, the server automatically strips `allow-same-origin` from the `sandbox` attribute (`sandbox="allow-scripts allow-forms allow-popups"`), even if a custom `sandbox` string includes it. This guarantees that embedded frames on untrusted routes run in an opaque `null` origin and cannot read host cookies, `localStorage`, or parent DOM nodes.
* **URL and Trusted Types enforcement**: Dynamic `src` bindings are validated against `SECURITY_SAFE_URL` (blocking `javascript:` and `vbscript:` schemes), and dynamic `srcDoc` updates are wrapped through the browser's Trusted Types policy before assignment.

## MCP App embeds (`<McpApp>`)

`<McpApp uri="ui://server/resource">` (see
[Components](components#agent-tools-and-mcp-apps)) renders on the same web
viewport as `<HTML>`, but the runtime owns the frame. The frame is never a plain
`<HTML>`:

*   **Resolution**: the client evaluates the embed's `uri` (a literal, or an
    expression that is resolved again whenever its value changes) and asks a
    resolver what to load. If the app registered the host function
    `mcp.readResource` (`Aether.host.register` on the web,
    `HostFunctionRegistry` on Android, the iOS registry), that function answers
    with `{format, url | html, meta}`. Its answer is always untrusted. Otherwise
    the client calls the Aether server's
    `GET /_aether/api/v1/mcp_apps/resolve?uri=…&server=…&accept=html`. It calls
    it on the page's origin on the web, and on the base URL the screen was
    loaded from on mobile. Only `format: "html"` and http(s) URLs are accepted.
*   **Isolation**: on every platform the embed loads with scripts enabled and an
    opaque origin, trusted or not. On the web it is
    `<iframe sandbox="allow-scripts">`, never with `allow-same-origin`. On
    Android it is a `WebView` with no file or content access and no DOM storage.
    On iOS it is a `WKWebView` with a non-persistent data store. The content
    security policy comes from the resource (`_meta.ui.csp`, applied by the
    server's proxy as response headers). Camera, microphone, geolocation and
    clipboard-write are granted (`allow`) only to embeds that
    `sandbox.trusted_embeds` in `aether_app_config.json` trusts, and only those
    the resource asks for.
*   **Host functions**: on the web, `mcp.readResource` receives
    `{server, uri, accept: ["html"], embedId}` and returns the resolution object
    (or a promise of it). On Android and iOS its arguments are strings (`accept`
    is the JSON text `["html"]`), and it returns the resolve JSON as UTF-8
    bytes.
*   **Layout**: before the app reports its size, the frame keeps a fixed 150 px
    (dp) placeholder height. It loads lazily on the web.
*   **Slot state**: the client writes `mcp_apps.<id>.status` (`"loading"`,
    `"ready"` or `"error"`), `mcp_apps.<id>.format` (`"html"`),
    `mcp_apps.<id>.error` and `mcp_apps.<id>.kind` (`resolve`, `format`,
    `policy`, `handshake`, `crashed` or `render`). These keys are owned by the
    runtime, and layouts read them but never write them.
*   **Failures**: when an embed fails, it runs `onError`
    (`$event = {error, kind}`) and then trips the nearest `<ErrorBoundary>`.
    Resetting the boundary resolves the embed again. With no boundary, the embed
    keeps its empty reserved box. An app that loads but sends no `ui/initialize`
    within 10 s fails with `handshake`. A web view whose process dies fails with
    `crashed`.

### The SEP-1865 bridge

The client is the MCP Apps host, speaking JSON-RPC 2.0 over `postMessage`.
Android and iOS inject a small `postMessage` shim into the page, so the app
talks to the host the same way it does on the web.

| From the app                   | The client                                  |
| :----------------------------- | :------------------------------------------ |
| `ui/initialize`                | Replies with `protocolVersion:              |
:                                : "2026-01-26"`, `hostInfo`,                  :
:                                : `hostCapabilities` and `hostContext`        :
:                                : (`theme`, `displayMode`,                    :
:                                : `availableDisplayModes\: ["inline"]`,       :
:                                : `styles.variables` from the design tokens   :
:                                : on the web; empty on Android and iOS for    :
:                                : now).                                       :
| `ui/notifications/initialized` | Marks the app ready, then sends             |
:                                : `ui/notifications/tool-input {arguments\:   :
:                                : input}` and `ui/notifications/tool-result`  :
:                                : (from `result`). It sends each one again    :
:                                : whenever its value changes (deep equality). :
| `tools/call {name, arguments}` | Runs `onToolCall` with `$event = {name,     |
:                                : arguments}`, then replies with the embed's  :
:                                : tool-call result, or `{}`.                  :
| `ui/message`,                  | Runs `onMessage` / `onContextUpdate` with   |
: `ui/update-model-context`      : the request's params, and replies `{}`.     :
| `ui/open-link {url}`           | Runs `onOpenLink`, or opens the http(s) URL |
:                                : in a new browsing context. Any other scheme :
:                                : gets an error.                              :
| `ui/request-display-mode`      | Replies `{mode: "inline"}`. Only inline     |
:                                : embeds exist so far.                        :
| `ui/notifications/size-changed | Sets the frame's height (capped at 20000).  |
: {height}`                      :                                             :
| Anything else                  | Replies with JSON-RPC error `-32601`.       |

The host also sends `ui/notifications/host-context-changed` when the theme
changes, and `ui/resource-teardown` before it replaces an app's document (when
the URI changes, on retry, or when the page goes away).

Only messages from the embed's own frame are accepted (`event.source` on the
web, the web view's main frame on mobile), and only after the client loaded that
frame's document. None of them reaches the generic `onMessage` of an `<HTML>`
element. A handler that fails is reported to the app as a JSON-RPC error and
never trips the error boundary.

> **Web note:** `$event` keeps only primitive top-level fields on the web for
> now, so `onToolCall` reads `$event.name` but not `$event.arguments`. Native
> clients pass the whole object.
