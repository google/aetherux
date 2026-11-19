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
title: "Server orchestration"
layout: "default"
---

You can compile Aether layouts ahead of time (AOT) for static hosting or serve them dynamically just in time (JIT) from the Aether server or in-process backend services.

## Server modes

Aether provides separate server configurations for local development and production serving.

### Development server

The development server includes live reload and interactive inspection tools:

*   Starts the local Rust HTTP server on `http://localhost:8080` with in-process
    Compose, SwiftUI, JSX, Flutter, and Markdown compilation.
* Watches source files and broadcasts live UI and state updates over Server-Sent Events (SSE).
* Serves the **Aether Studio** workbench at `/_aether/studio`.
* Prints a terminal QR code and LAN address for testing on physical mobile devices.

Use the following `make` targets to manage the development server:

```bash
make dev        # Start development server
make status     # Check server status
make restart    # Restart development server
make stop       # Stop background server
```

### Production server

The production server is optimized for low-latency serving:

* Runs the release binary with in-memory layout caching.
* Serves binary UI payloads for native clients (Android, iOS, Windows, and Flutter) and SSR HTML pages for web clients.
* Disables development-only Studio and log-streaming endpoints.

Start the production server with the following command:

```bash
make server
```

## Serving models

You can deploy Aether using three serving models depending on your application's requirements:

```text
               ┌──────────────────────┐
               │ Static CDN Mode      │  -> Prebuilt UI bundle / .html on Cloud Storage / CDN
               ├──────────────────────┤
Aether Serving │ Rust Native Server   │  -> Dynamic SSR, UI payloads, and SSE streaming
               ├──────────────────────┤
               │ Native In-Process FFI│  -> C++ / Go / Java / Rust services compile directly
               └──────────────────────┘
```

1. **Static CDN mode (recommended for content and documentation)**: Precompile all routes into static HTML, route-script, and native UI artifacts hosted on object storage behind a CDN.
2. **Rust server (recommended for dynamic web and mobile apps)**: Run the Aether HTTP/2 server to serve dynamic routes and push real-time channel updates over SSE.
3. **In-process native FFI (for C++, Go, Java, and Rust backends)**: Embed the Aether engine directly inside existing backend services over a C ABI without network IPC overhead.

## In-process native FFI and host adapters

Backend services written in C++, Java (JNI), Go, or Rust can embed the Aether core engine in-process using the C-ABI headers in `protocol/include/aether/`:

```text
┌────────────────────────────────────────────────────────────────────────┐
│                   Host Process (C++ / Java / Go)                       │
│                                                                        │
│  ┌──────────────────────┐             ┌─────────────────────────────┐  │
│  │ Host Service Handler │ ──(C-ABI)── │      Aether Core Engine     │  │
│  └──────────────────────┘             │                             │  │
│             │                         │ • UPB Layout Transcoders    │  │
│             │   AetherConfigHooks     │ • EntityArena & StateDelta  │  │
│             └──────(VTable)─────────► │ • CEL Evaluation Engine     │  │
│                                       │ • Memory Slab Quota Guards  │  │
│                                       └─────────────────────────────┘  │
└────────────────────────────────────────────────────────────────────────┘
```

### Inversion of control with `AetherConfigHooks`

The Aether core engine doesn't depend on vendor-specific configuration or telemetry SDKs. Instead, host applications pass their own infrastructure callbacks (for feature flags, dynamic limits, and metrics) through the `AetherConfigHooks` C-ABI vtable defined in `aether/aether_config.h`:

```cpp
#include "aether/aether.h"
#include "aether/aether_config.h"
#include "aether/aether.hpp"

aether::AetherConfigHooks CreateHostConfigHooks() {
  aether::AetherConfigHooks hooks{};

  // 1. Dynamic feature flags and killswitches (such as OpenFeature or custom config services)
  hooks.is_feature_enabled = [](const char* name, AetherRequestHandle* req, void* ctx) -> bool {
    if (req != nullptr) {
      auto* request_context = static_cast<const HostRequestContext*>(req);
      return request_context->IsExperimentActive(name);
    }
    return HostConfig::GetBool(name, true);
  };

  // 2. Dynamic memory and execution limits
  hooks.get_int_flag = [](const char* name, int64_t def, AetherRequestHandle*, void*) -> int64_t {
    return HostConfig::GetInt64(name, def);
  };

  // 3. Telemetry and metrics (such as OpenTelemetry or Prometheus)
  hooks.increment_counter = [](const char* metric, int64_t count, AetherRequestHandle*, void*) {
    HostMetrics::Counter(metric)->IncrementBy(count);
  };

  hooks.record_latency_us = [](const char* metric, uint64_t latency_us, AetherRequestHandle*, void*) {
    HostMetrics::LatencyDistribution(metric)->Record(latency_us);
  };

  return hooks;
}
```

### Per-request context passing

When transcoding a screen, the host service can pass an opaque per-request pointer (`AetherRequestHandle*`, such as the active RPC request context). The engine forwards this pointer back to every `AetherConfigHooks` callback without extra heap allocations, allowing request-scoped experiment evaluation and trace propagation.

### Production safety guarantees for host embedding

1. **Panic containment**: Every C-ABI and JNI boundary is wrapped in `catch_unwind`. Rust panics are caught and translated into structured `AetherStatus` error codes rather than aborting the host process.
2. **Host allocator integration**: Allocations route through standard C `malloc` and `free`, integrating with the host process allocator (such as `jemalloc`, `tcmalloc`, or `mimalloc`) for accurate memory accounting.
3. **Per-request slab quotas**: Memory arenas enforce per-request allocation limits (1 MB by default), rejecting oversized requests with `AETHER_RESOURCE_EXHAUSTED`.
4. **Static bundle fallback**: If dynamic JIT transcoding is disabled by a killswitch flag or encounters an error, the engine falls back to serving precompiled static bundles.

## HTTP endpoints

The Aether server exposes the following endpoints for route rendering, real-time subscriptions, and development diagnostics:

| Endpoint                                     | Format      | `Content-Type`              | Purpose                       |
| :------------------------------------------- | :---------- | :-------------------------- | :---------------------------- |
| `GET /{route}`                               | HTML        | `text/html`                 | Serves the route's HTML page  |
:                                              :             :                             : for initial document loads    :
:                                              :             :                             : and SPA navigations. See      :
:                                              :             :                             : [Route                        :
:                                              :             :                             : transport](#route-transport). :
| `GET                                         | ES module   | `text/javascript`           | Serves the content-addressed  |
: /_aether/scripts/routes/{route}.{hash}.js`   :             :                             : route script. Unknown hashes  :
:                                              :             :                             : return `404`.                 :
| `GET /{route}?format=binary`                 | Binary      | `application/octet-stream`  | Serves binary UI payloads for |
:                                              :             :                             : Android, iOS, Windows, and    :
:                                              :             :                             : Flutter clients (also         :
:                                              :             :                             : `Accept:                      :
:                                              :             :                             : application/octet-stream`).   :
| `POST                                        | JSON        | `application/json`          | Publishes layout updates or   |
: /_aether/api/v1/publish?channel={name}`      :             :                             : state deltas to active        :
:                                              :             :                             : channel subscribers.          :
| `GET                                         | Server-Sent | `text/event-stream`         | Streams real-time updates for |
: /_aether/api/v1/subscribe?channel={name}`    : Events      :                             : the requested channels to     :
:                                              :             :                             : connected clients.            :
| `GET                                         | JSON        | `application/json`          | Resolves an `<McpApp>` embed  |
: /_aether/api/v1/mcp_apps/resolve?uri={…}`    :             :                             : against the app's MCP         :
:                                              :             :                             : servers. See [MCP App         :
:                                              :             :                             : embeds](#mcp-app-embeds).     :
| `GET                                         | HTML        | `text/html;profile=mcp-app` | Serves an MCP App resource    |
: /_aether/api/v1/mcp_apps/resource?uri={…}`   :             :                             : under the Content Security    :
:                                              :             :                             : Policy its `_meta.ui.csp`     :
:                                              :             :                             : declares.                     :
| `GET                                         | JSON        | `application/json`          | *(Dev only)* Returns route    |
: /_aether/api/dev/node_metrics?route={route}` :             :                             : node count, tree depth, and   :
:                                              :             :                             : style metrics.                :
| `POST /_aether/api/dev/csp-report`           | CSP report  | `application/csp-report`,   | *(Dev only)* Logs Content     |
:                                              :             : `application/reports+json`  : Security Policy violation     :
:                                              :             :                             : reports.                      :
| `GET /_aether/api/dev/logs`                  | JSON, text, | `application/json`,         | *(Dev only)* Queries buffered |
:                                              : or Markdown : `text/plain`,               : client and server runtime     :
:                                              :             : `text/markdown`             : logs (`format=terminal`,      :
:                                              :             :                             : `json`, or `ai`).             :
| `GET /_aether/api/dev/logs/stream`           | Server-Sent | `text/event-stream`         | *(Dev only)* Streams live     |
:                                              : Events      :                             : client and server logs.       :
| `POST /_aether/api/dev/logs/clear`           | JSON        | `application/json`          | *(Dev only)* Clears the       |
:                                              :             :                             : in-memory development log     :
:                                              :             :                             : buffer.                       :

### Route transport

On the web, every route uses a unified HTML-plus-module-script transport:

* **Full document navigations** (`Sec-Fetch-Dest: document` or `iframe`) receive the HTML page with the route script inlined so the first load requires no extra script round-trip.
* **SPA navigations** (any other `Sec-Fetch-Dest`) receive the HTML page with the route script referenced externally (`/_aether/scripts/routes/{route}.{hash}.js`) and a `Link: <...>; rel=modulepreload` header so the browser begins fetching the script immediately. These responses include `Vary: Sec-Fetch-Dest`.
* **Untrusted routes** also emit a `{route}.{hash}.sandbox.js` bundle that loads only inside the isolated sandbox iframe.
* **Caching headers**: Every route response includes a salted `ETag` (returning `304 Not Modified` on `If-None-Match`), `X-Aether-Route`, and `X-Aether-Trust`.

### Content Security Policy

Every Aether web page enforces a strict hash-based Content Security Policy (CSP):

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

* **Build-time and SSR hashing**: When assembling a page, SSR computes SHA-256 hashes for the framework inline scripts it emits and writes `<meta http-equiv="Content-Security-Policy">` immediately after `<meta charset>`. Route content is inserted afterward, so user route markup can never inject additional hashes into the policy.
* **HTTP response header**: The Aether server sends the same policy in the `Content-Security-Policy` response header.
* **No `unsafe-inline` or `unsafe-eval`**: All external scripts must come from `'self'` or an origin explicitly declared in a plugin import map (`web.plugins.<name>.imports` in `aether_app_config.json`).
* **Trusted Types**: All DOM script sinks in the web runtime pass through the `aether` Trusted Types policy, which permits only same-origin script URLs.
* **Development CSP reporting**: In development mode, the server appends `report-uri /_aether/api/dev/csp-report` to log any CSP violations to the Studio console and `bin/aether logs`.

## Server action endpoints

`Aether.serverAction(url, ...)`, `http.post(...)` in Flutter, and
`<form onSubmit>` send requests to your application's backend endpoints rather
than the Aether layout server. By default, actions send JSON over HTTP `POST`
across all platforms. To route specific endpoints over gRPC or gRPC-Web instead,
configure the `endpoints` block in `aether_app_config.json`:

```json
{
  "endpoints": {
    "default": { "mobile": "http", "web": "http", "timeout_ms": 10000 },
    "routes": {
      "/api/checkout": { "mobile": "grpc" },
      "/api/orders/*": {
        "mobile": "grpc",
        "web": "grpc",
        "grpc_service": "orders.v1.OrderService",
        "grpc_method": "MutateOrder",
        "origin": "https://orders-api.example.com",
        "timeout_ms": 5000
      }
    }
  }
}
```

The compiler matches each action URL at build time using exact route match first, then longest `*` prefix match, and finally `default`. If a gRPC route omits `grpc_service` and `grpc_method`, it defaults to `aetherux.protocol.AetherActionService/SubmitAction` (`protocol/action_service.proto`), passing the action URL in `FormData.action`.

For details on how JSON payloads map to state updates and entities, see [Request and response encoding](state#request-and-response-encoding).

### gRPC on mobile and the web

* **Android and iOS**: Host apps with an existing gRPC channel can register an `AetherGrpcTransport` (`AetherGrpc.transport` on Android, `AetherEnvironment.shared.grpcTransport` on iOS). If no custom transport is registered, the mobile SDK sends gRPC-Web (`application/grpc-web+proto`) over its standard HTTP client.
* **Web**: Endpoints configured with `"web": "grpc"` use the lazy `plugins/grpc.js` codec to send `POST {origin}{grpc_path}` with `Content-Type: application/grpc-web+proto`, `X-Grpc-Web: 1`, `X-Aether-Platform: web`, `X-Aether-Rollback-Id`, and `grpc-timeout`.

When calling a cross-origin gRPC-Web endpoint from a browser, configure the backend's CORS policy to allow the gRPC-Web request headers and expose the status trailers:

```text
Access-Control-Allow-Origin: https://app.example.com
Access-Control-Allow-Methods: POST
Access-Control-Allow-Headers: content-type, x-grpc-web, x-aether-rollback-id, x-aether-platform, grpc-timeout
Access-Control-Expose-Headers: grpc-status, grpc-message
```

### Endpoint compiler diagnostics

The compiler validates `endpoints` configuration and action URLs at build time and emits the following diagnostics when misconfigurations are detected:

| Code | Severity | Condition |
| :--- | :--- | :--- |
| `AE2108` | Error | The action URL is a bare identifier (such as `"checkout"`) instead of a relative `/path` or `https://` URL. |
| `AE2109` | Error | The `endpoints` block is invalid (unknown transport, only one of `grpc_service` or `grpc_method` specified, a route under `/_aether/`, or a non-HTTPS `origin`). |
| `AE2110` | Error | An action URL resolves to gRPC while specifying `multipart/form-data` encoding. |
| `AE2112` | Warning | A native HTML `<form action>` attribute resolves to gRPC on the web; the attribute is dropped in favor of `onSubmit`. |

## Server push (pub/sub channels)

Aether supports real-time server-pushed UI and state updates over Server-Sent Events (SSE). Backend services publish updates to named channels, and active screens subscribed to those channels update in place without polling.

### Publish updates to a channel

Send an HTTP `POST` request to `/_aether/api/v1/publish?channel=<name>` to broadcast an update to all clients subscribed to that channel:

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{
    "event": "state_delta",
    "dynamic_state": {
      "scoreHome": 2,
      "scoreAway": 1,
      "gameClock": "84:12"
    }
  }'
```

You can publish three types of payloads to a channel:

1. **State updates**: Key-value dictionaries or `state_delta` patch operations that update bound UI nodes in place.
2. **Subtree layout updates**: Updated UI subtrees keyed by node ID.
3. **Full screen responses**: Complete `LayoutResponse` payloads containing updated styles, state, and layout trees.

### Subscribe a screen to channels

Declare the `channels` parameter on `@Screen(channels = [...])` in Compose,
`@Screen(channels: [...])` in SwiftUI and Flutter, or `<Screen>` in JSX. Client
runtimes automatically open and manage the SSE subscription while the screen is
active:

\=== "Compose"

<!-- snippet: file
@Composable fun LiveScoreboard() { Text("LiveScoreboard") }
@Composable fun LiveChatFeed() { Text("LiveChatFeed") }
-->

```kotlin
@Screen(
  title = "Live Match",
  channels = ["matches/101", "chat/101"],
)
@Composable
fun LiveMatchScreen() {
  Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    LiveScoreboard()
    LiveChatFeed()
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(
  title: "Live Match",
  channels: ["matches/101", "chat/101"]
)
struct LiveMatchScreen: View {
  var body: some View {
    VStack(spacing: 12) {
      Text("Live Scoreboard")
      Text("Live Chat Feed")
    }
  }
}
```

=== "JSX"

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
function LiveChatFeed() { return <Text>Chat</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101", "chat/101"],
};

export default function LiveMatchScreen() {
  return (
    <VStack style={{ gap: 12 }}>
      <LiveScoreboard />
      <LiveChatFeed />
    </VStack>
  );
}
```

\=== "Flutter"

<!-- snippet: file
class LiveScoreboard extends StatelessWidget {
  const LiveScoreboard({super.key});
  @override
  Widget build(BuildContext context) => const Text('2 - 1');
}
class LiveChatFeed extends StatelessWidget {
  const LiveChatFeed({super.key});
  @override
  Widget build(BuildContext context) => const Text('Chat');
}
-->

```dart
@Screen(
  title: 'Live Match',
  channels: ['matches/101', 'chat/101'],
)
class LiveMatchScreen extends StatelessWidget {
  const LiveMatchScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return const Column(
      children: [
        LiveScoreboard(),
        LiveChatFeed(),
      ],
    );
  }
}
```

## MCP App embeds

An `<McpApp uri="ui://…">` embed shows an
[MCP App](https://modelcontextprotocol.io) resource from an MCP server. Unless
the embedding host registers its own `mcp.readResource` resolver, clients ask
the Aether server to resolve the resource. The server reads it over MCP
Streamable HTTP and serves it from a content-hashed, cacheable proxy URL.

### Configure MCP servers

List the servers in the `mcp` block of `aether_app_config.json`, and grant trust
in `sandbox.trusted_embeds`:

```json
{
  "mcp": {
    "servers": {
      "flights": {
        "url": "https://flights.example.com/mcp",
        "transport": "streamable_http",
        "headers": { "X-Api-Version": "1" },
        "auth": { "credential_provider": "flights" },
        "uri_prefixes": ["ui://flights/"],
        "formats": ["html"]
      }
    },
    "embeds": {
      "accepted_formats": ["html"],
      "resolver": "server",
      "cache_ttl_seconds": 300,
      "max_concurrent": 4,
      "timeout_ms": 10000
    }
  },
  "sandbox": {
    "trusted_routes": ["index.tsx"],
    "trusted_embeds": [ { "server": "flights", "uris": ["ui://flights/*"] } ]
  }
}
```

Every key is optional. Without an `mcp` block, the server resolves no embeds.

| Key                                       | Default             | Meaning                        |
| :---------------------------------------- | :------------------ | :----------------------------- |
| `servers.<name>`                          | —                   | A server name of 1–64          |
:                                           :                     : characters from                :
:                                           :                     : `[A-Za-z0-9_-]`.               :
| `servers.<name>.url`                      | required            | The Streamable HTTP endpoint   |
:                                           :                     : (`http\://` or `https\://`,    :
:                                           :                     : with no credentials in the     :
:                                           :                     : URL).                          :
| `servers.<name>.transport`                | `"streamable_http"` | The only transport in this     |
:                                           :                     : release.                       :
| `servers.<name>.headers`                  | `{}`                | Extra request headers.         |
:                                           :                     : `Authorization`, `Cookie`,     :
:                                           :                     : `Host`, `Mcp-Session-Id`,      :
:                                           :                     : `MCP-Protocol-Version`,        :
:                                           :                     : `Accept`, `Content-Type`,      :
:                                           :                     : `Proxy-*`, and other headers   :
:                                           :                     : the transport owns are         :
:                                           :                     : rejected.                      :
| `servers.<name>.auth.credential_provider` | none                | The server sends               |
:                                           :                     : `Authorization\: Bearer        :
:                                           :                     : <token>` with the token read   :
:                                           :                     : from the environment variable  :
:                                           :                     : `AETHER_MCP_CREDENTIAL_<NAME>` :
:                                           :                     : (the provider name in upper    :
:                                           :                     : case, with `-` replaced by     :
:                                           :                     : `_`). If the variable is       :
:                                           :                     : unset, the resolution fails.   :
:                                           :                     : Secrets never live in the      :
:                                           :                     : config file.                   :
| `servers.<name>.uri_prefixes`             | `[]`                | The `ui://` prefixes routed to |
:                                           :                     : this server when an embed      :
:                                           :                     : names no server. Two servers   :
:                                           :                     : can't claim the same prefix.   :
| `servers.<name>.formats`                  | any                 | What the server serves:        |
:                                           :                     : `"html"` and/or `"aether"`.    :
| `embeds.accepted_formats`                 | any                 | The app-wide format            |
:                                           :                     : preference.                    :
| `embeds.resolver`                         | `"server"`          | `"host"` turns off server-side |
:                                           :                     : resolution, leaving it to the  :
:                                           :                     : embedding host's               :
:                                           :                     : `mcp.readResource`.            :
| `embeds.cache_ttl_seconds`                | `300`               | How long a successful read is  |
:                                           :                     : reused (0 to 86400). Also the  :
:                                           :                     : `max-age` of versioned proxy   :
:                                           :                     : responses.                     :
| `embeds.max_concurrent`                   | `4`                 | The maximum number of upstream |
:                                           :                     : reads in flight at once (1 to  :
:                                           :                     : 64).                           :
| `embeds.timeout_ms`                       | `10000`             | The deadline for one upstream  |
:                                           :                     : resolution (100 to 60000).     :

A malformed `mcp` block or `trusted_embeds` rule fails `bin/aether build` with
an error naming the key. The development server logs the error, and resolutions
fail with `500` until you fix it.

**Routing.** An explicit server (`<McpApp server="flights">`) always wins.
Otherwise, the server with the longest matching `uri_prefixes` entry is used.
Otherwise, if exactly one server is configured, it's used. Otherwise the embed
fails with error kind `resolve`.

**Trust.** Embeds are untrusted by default. An embed is trusted only when a
`sandbox.trusted_embeds` rule names its server and one of the rule's `uris`
globs matches its URI (an exact URI, or a prefix ending in `*`). Trust never
comes from the layout or the embedded content. It decides only whether the host
may grant the resource's `_meta.ui.permissions`. The frame is always
`sandbox="allow-scripts"`.

### Resolve an embed

`GET`
`/_aether/api/v1/mcp_apps/resolve?uri=<ui://…>[&server=<name>][&accept=html]`
returns JSON:

```json
{
  "format": "html",
  "url": "/_aether/api/v1/mcp_apps/resource?server=flights&uri=ui%3A%2F%2Fflights%2Fsearch&v=3f2a9c0d1e4b5a67",
  "meta": {
    "csp": { "connectDomains": [], "resourceDomains": [], "frameDomains": [], "baseUriDomains": [] },
    "permissions": [],
    "prefersBorder": null,
    "domain": null
  },
  "trusted": false
}
```

Errors return `{"error": "<message>", "kind": "resolve" | "format" | "policy"}`
with one of the following statuses:

| Status | Kind      | Cause                       |
| :----- | :-------- | :-------------------------- |
| `400`  | `resolve` | `uri` is missing, repeated, |
:        :           : not `ui\://…`, or holds     :
:        :           : spaces, control characters, :
:        :           : or `.` / `..` segments.     :
| `404`  | `resolve` | No server routes the URI,   |
:        :           : the named server is         :
:        :           : unknown, or the server has  :
:        :           : no such resource.           :
| `404`  | `policy`  | `embeds.resolver` is        |
:        :           : `"host"`.                   :
| `415`  | `format`  | No requested format is both |
:        :           : accepted by the app and     :
:        :           : served by the server, or    :
:        :           : the resource has no         :
:        :           : `text/html;profile=mcp-app` :
:        :           : content.                    :
| `500`  | `resolve` | The `mcp` configuration is  |
:        :           : invalid. Details go to the  :
:        :           : server log, not the         :
:        :           : response.                   :
| `502`  | `resolve` | The MCP server failed, sent |
:        :           : an invalid response, or the :
:        :           : credential provider has no  :
:        :           : credential.                 :
| `504`  | `resolve` | The MCP server didn't       |
:        :           : answer within `timeout_ms`. :

### Serve the resource

`GET /_aether/api/v1/mcp_apps/resource?server=<s>&uri=<…>&v=<hash>` serves the
resource's HTML as `text/html;profile=mcp-app` with these headers:

*   `Content-Security-Policy`: Built from the resource's `_meta.ui.csp`:

    ```text
    default-src 'none'; script-src 'unsafe-inline' <resourceDomains>; style-src 'unsafe-inline' <resourceDomains>; img-src data: <resourceDomains>; font-src <resourceDomains>; media-src <resourceDomains>; connect-src <connectDomains>; frame-src <frameDomains>; base-uri <baseUriDomains>; frame-ancestors 'self'; sandbox allow-scripts
    ```

    Empty lists become `'none'`. Each domain must be a plain host source
    (`[scheme://]host[:port][/path]`, with scheme `http`, `https`, `ws`, or
    `wss` and an optional leading `*.`). The server drops any other token, such
    as keywords (`'unsafe-eval'`), a bare `*`, `data:`, or anything containing
    `;`, `,`, quotes, spaces, or control characters, so a resource can't inject
    directives or headers. `sandbox allow-scripts` keeps the document in an
    opaque origin even when it's opened directly instead of in the host's
    sandboxed frame.
*   `X-Aether-Trust`: `trusted` or `untrusted`.
*   `X-Content-Type-Options`: `nosniff`.
*   `Cache-Control`: `public, max-age=<cache_ttl_seconds>, immutable` when `v`
    matches the current content hash, which covers the HTML, the sanitized
    metadata, and the trust decision. If `v` is stale or missing, the response
    is `no-store`.

### The upstream MCP client

For each read that isn't in the cache, the server sends three requests:
`initialize` (`protocolVersion: "2025-06-18"`,
`clientInfo.name: "aetherux-server"`), the `notifications/initialized`
notification, and `resources/read`.

*   Requests carry `Accept: application/json, text/event-stream`, the
    `Mcp-Session-Id` the server returned, and `MCP-Protocol-Version`.
*   The client accepts both JSON and SSE responses, and ends the session with
    `DELETE` afterwards.
*   It selects the first `contents[]` entry with MIME type
    `text/html;profile=mcp-app`, decoding `blob` as base64 when needed.
*   It reads `_meta.ui` from that entry, falling back to the result's
    `_meta.ui`.

Requests are built only from the config: the app user's cookies,
`Authorization`, and other request headers are never forwarded. Redirects aren't
followed. Concurrent requests for the same `(server, uri)` share one upstream
read. Resources larger than 8 MiB are rejected.

## Server configuration

Configure the host, port, TLS certificates, and compression settings in the `server` block of `aether_app_config.json`:

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "pid_file": ".aether.pid",
    "tls": {
      "enabled": false,
      "port": 8443,
      "cert_file": "certs/server.crt",
      "key_file": "certs/server.key"
    },
    "compression_dictionary": true
  }
}
```

*   **Shared Brotli dictionary (`compression_dictionary`)**: Off unless set to
    `true`. When on, `aether build` writes `_aether/dict/aether_v1.dict` and
    pages link it with `<link rel="compression-dictionary">`; when off, pages
    carry no link.
* **HTTP/2 cleartext (`h2c`)**: Enabled by default on the primary port (`8080`) with automatic negotiation for HTTP/1.1 browsers and multiplexed HTTP/2 mobile clients.
* **Locale negotiation**: The `i18n` block in `aether_app_config.json` controls which locales the server negotiates from URL prefixes, `?lang=`, the `ae_locale` cookie, and `Accept-Language`. See [Internationalization](i18n#locale-negotiation).
* **Standalone TLS (HTTPS)**: Set `"tls.enabled": true` with certificate and key paths, or pass `--tls`, `--cert-file <path>`, `--key-file <path>`, and `--tls-port <port>` on the command line.
