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
title: "Configure the server"
sidebar_title: "Configure the server"
description: "Run Aether in static CDN, Rust HTTP/2 + SSE, or in-process C-ABI FFI mode, and configure endpoints, gRPC, pub/sub channels, and MCP App proxies."
layout: "default"
---

Serve compiled Aether routes in three ways: prebuilt files on a **static CDN**,
the **Rust HTTP/2 and SSE server** (`aether server`), or **in-process C-ABI
FFI** embedded inside C++, Go, Java, or Rust backends.

## Development vs. production server

*   **Development (`aether dev`)**: Compiles `.kt`, `.swift`, `.tsx`, `.dart`,
    `.md`, and `.a2ui` routes in-process on `http://localhost:8080`, streams hot
    reload over SSE, serves Aether Studio at `/_aether`, and aggregates client
    logs (`aether logs`).
*   **Production (`aether server`)**: Serves precompiled `dist/` bundles from
    RAM with HTTP/2 cleartext (`h2c`) auto-negotiation, optional TLS, and SSE
    channels, disabling Studio and dev endpoints:

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "tls": { "enabled": false, "port": 8443, "cert_file": "certs/s.crt", "key_file": "certs/s.key" },
    "compression_dictionary": true
  }
}
```

Setting `"compression_dictionary": true` emits `_aether/dict/aether_v1.dict` and
links `<link rel="compression-dictionary">` on web responses.

## HTTP endpoints, route transport, and CSP

| Endpoint | Format | Purpose |
| :--- | :--- | :--- |
| `GET /{route}` | `text/html` | Full navigations inline the route script; SPA navigations link `/_aether/scripts/routes/{route}.{hash}.js` with `Link: rel=modulepreload` and `Vary: Sec-Fetch-Dest`. Stamps salted `ETag`, `X-Aether-Route`, and `X-Aether-Trust`. |
| `GET /{route}?format=binary` (or `.pb`) | `application/octet-stream` | Serves binary Protocol Buffer `LayoutResponse` payloads to Android, iOS, Flutter, and React Native clients. |
| `POST /_aether/api/v1/publish?channel={c}` | `application/json` | Broadcasts `state_delta`, subtree, or full `LayoutResponse` updates to active SSE channel subscribers. |
| `GET /_aether/api/v1/subscribe?channel={c}` | `text/event-stream` | Streams real-time channel updates to connected web and mobile clients. |
| `GET /_aether/api/v1/mcp_apps/{resolve,resource}` | `json` / `mcp-app` | Resolves and proxies `<McpApp>` `ui://` resources with sanitized CSP headers. |

Every SSR page stamps SHA-256 hashes for framework inline scripts into both the
HTTP `Content-Security-Policy` header and `<meta
http-equiv="Content-Security-Policy">` before inserting route markup—with no
`unsafe-inline` or `unsafe-eval`, and with DOM script sinks gated by the
`aether` Trusted Types policy.

## Backend action endpoints and gRPC (`endpoints`)

`Aether.serverAction(url, ...)` and `<form onSubmit>` post JSON over HTTP by
default. Configure per-route HTTP or gRPC routing in `aether_app_config.json`:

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
        "origin": "https://orders-api.example.com"
      }
    }
  }
}
```

*   **gRPC transport**: Omit `grpc_service` and `grpc_method` to target
    `aetherux.protocol.AetherActionService/SubmitAction`. Mobile apps can attach
    a native channel (`AetherGrpc.transport` on Android,
    `AetherEnvironment.shared.grpcTransport` on iOS) or fall back to gRPC-Web;
    browsers load the lazy `grpc` plugin (`application/grpc-web+proto`—expose
    `grpc-status` and `grpc-message` in CORS).
*   **Diagnostics**: `AE2108` rejects bare non-path action names; `AE2109`
    flags malformed `endpoints` blocks; `AE2110` rejects gRPC with
    `multipart/form-data`; `AE2112` warns when HTML `<form action>` resolves to
    web gRPC.

## Real-time SSE pub/sub channels

Subscribe any screen to named channels via `@Screen(channels = ["matches/101"])`
in Compose, SwiftUI, and Flutter, or
`export const metadata = { channels: ["matches/101"] }` in JSX:

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101"],
};

export default function LiveMatchScreen() {
  return <LiveScoreboard />;
}
```

Publish state deltas or subtree updates from any backend service:

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{"event":"state_delta","dynamic_state":{"scoreHome":2,"scoreAway":1}}'
```

## In-process native FFI and host adapters

C++, Java, Go, and Rust services can link the Aether engine directly via the C
headers in `protocol/include/aether/` (`aether/aether.h`,
`aether/aether_config.h`) without network IPC:

*   **`AetherConfigHooks` vtable**: Inject host callbacks (`is_feature_enabled`,
    `get_int_flag`, `increment_counter`, `record_latency_us`) receiving an
    opaque per-request `AetherRequestHandle*` pointer with zero extra heap
    allocations.
*   **Production safety**: Every C-ABI and JNI boundary wraps calls in
    `catch_unwind`, routes allocations through host `malloc` and `free`, caps
    per-request arenas (`1 MB` default, returning `AETHER_RESOURCE_EXHAUSTED`),
    and falls back to precompiled static bundles if JIT is disabled.

## MCP App embeds

Configure upstream Streamable HTTP MCP servers under `mcp` and grant
permission-forwarding trust in `sandbox.trusted_embeds` (bearer tokens read
from `AETHER_MCP_CREDENTIAL_<NAME>` environment variables, never config files;
user cookies and `Authorization` headers are never forwarded upstream):

```json
{
  "mcp": {
    "servers": {
      "flights": {
        "url": "https://flights.example.com/mcp",
        "auth": { "credential_provider": "flights" },
        "uri_prefixes": ["ui://flights/"]
      }
    },
    "embeds": { "cache_ttl_seconds": 300, "timeout_ms": 10000 }
  },
  "sandbox": {
    "trusted_embeds": [{ "server": "flights", "uris": ["ui://flights/*"] }]
  }
}
```

Proxied HTML resources serve at `/_aether/api/v1/mcp_apps/resource` with
`sandbox allow-scripts` and sanitized `_meta.ui.csp` domain lists (`8 MiB` max
resource size).

## What's next

*   Host static bundles behind a CDN in [Deploy to production](production).
*   Configure session verifiers in [Authentication](auth).
*   Route A/B variants via `X-Aether-Variant` in
    [Run experiments](experimentation).
