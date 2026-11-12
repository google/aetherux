<!--
Copyright 2026 Google LLC

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
-->

# Sample server-action backends

Aether server actions (`serverAction(url, ...)`, `<form onSubmit>`) call your
own endpoints. Each endpoint is HTTP+JSON or gRPC, chosen separately for mobile
and web under `endpoints` in `aether_app_config.json` (see
[Server action endpoints](../../apps/aetherux/src/docs/server.md#server-action-endpoints)).
These two servers implement each contract with nothing but Node.js 18+, so you
can point an app at them while building your real backend.

| Sample                                     | Contract                             | Run                      |
| ------------------------------------------ | ------------------------------------ | ------------------------ |
| [`node-json`](node-json/server.js)         | HTTP `POST`, JSON params in, JSON    | `node                    |
:                                            : state envelope or value out          : node-json/server.js`     :
:                                            :                                      : (port 8081)              :
| [`node-grpc-web`](node-grpc-web/server.js) | gRPC-Web                             | `node                    |
:                                            : `AetherActionService/SubmitAction`\: : node-grpc-web/server.js` :
:                                            : `FormData` in, `ActionResponse` out, : (port 8082)              :
:                                            : status in the trailer frame          :                          :

Both serve the same small notes API and send the CORS headers a browser needs
when the app is on another origin (`ALLOWED_ORIGIN` narrows
`Access-Control-Allow-Origin`, default `*`).

## Pointing an app at them

```json
{
  "endpoints": {
    "default": { "mobile": "http", "web": "http", "origin": "http://localhost:8081" },
    "routes": {
      "/api/notes/*": {
        "mobile": "grpc",
        "web": "grpc",
        "origin": "http://localhost:8082"
      }
    }
  }
}
```

The `/api/notes/*` route names no `grpc_service` / `grpc_method`, so every
client calls the default `SubmitAction` method with the action URL in
`FormData.action`, which is what `node-grpc-web` dispatches on.

## Production

*   gRPC from a browser is always gRPC-Web. A native gRPC service needs a
    gRPC-Web front such as Envoy or ConnectRPC; `node-grpc-web` speaks gRPC-Web
    directly instead.
*   Generate the message code from `protocol/layout.proto` and
    `protocol/action_service.proto` rather than hand-writing it as these samples
    do to stay dependency-free.
*   Keep request and response contracts backward compatible: web and mobile
    clients built from older releases keep calling the endpoint after you
    deploy.
