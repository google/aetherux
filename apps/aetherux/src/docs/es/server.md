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
title: "Configurar el servidor"
sidebar_title: "Configurar el servidor"
description: "Ejecuta Aether en modo CDN estática, servidor HTTP/2 + SSE en Rust o FFI C-ABI en el mismo proceso, y configura endpoints, gRPC, canales pub/sub y proxies de MCP Apps."
layout: "default"
---

Sirve rutas de Aether compiladas de tres maneras: archivos precompilados
en una **CDN estática**, el **servidor HTTP/2 y SSE en Rust**
(`aether server`) o **FFI C-ABI en proceso** integrado dentro de backends
en C++, Go, Java o Rust.

## Servidor de desarrollo frente a producción

*   **Desarrollo (`aether dev`)**: Compila rutas `.kt`, `.swift`, `.tsx`,
    `.dart`, `.md` y `.a2ui` en proceso en `http://localhost:8080`,
    transmite recarga en caliente mediante SSE, sirve Aether Studio en
    `/_aether` y centraliza los registros del cliente (`aether logs`).
*   **Producción (`aether server`)**: Sirve paquetes `dist/` precompilados
    desde la RAM con negociación automática de HTTP/2 en texto plano
    (`h2c`), TLS opcional y canales SSE, deshabilitando Studio y los
    endpoints de desarrollo:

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

Configurar `"compression_dictionary": true` genera
`_aether/dict/aether_v1.dict` e incluye
`<link rel="compression-dictionary">` en las respuestas web.

## Endpoints HTTP, transporte de rutas y CSP

| Endpoint | Formato | Propósito |
| :--- | :--- | :--- |
| `GET /{route}` | `text/html` | Las navegaciones completas insertan en línea el script de la ruta; las navegaciones SPA enlazan `/_aether/scripts/routes/{route}.{hash}.js` con `Link: rel=modulepreload` y `Vary: Sec-Fetch-Dest`. Estampa `ETag` con sal, `X-Aether-Route` y `X-Aether-Trust`. |
| `GET /{route}?format=binary` (o `.pb`) | `application/octet-stream` | Sirve cargas útiles binarias `LayoutResponse` de Protocol Buffers a clientes de Android, iOS, Flutter y React Native. |
| `POST /_aether/api/v1/publish?channel={c}` | `application/json` | Difunde actualizaciones de `state_delta`, subárboles o `LayoutResponse` completas a los suscriptores activos del canal SSE. |
| `GET /_aether/api/v1/subscribe?channel={c}` | `text/event-stream` | Transmite actualizaciones del canal en tiempo real a los clientes web y móviles conectados. |
| `GET /_aether/api/v1/mcp_apps/{resolve,resource}` | `json` / `mcp-app` | Resuelve y actúa como proxy de recursos `ui://` de `<McpApp>` con encabezados CSP saneados. |

Cada página SSR estampa hashes SHA-256 para los scripts en línea del
framework tanto en el encabezado HTTP `Content-Security-Policy` como en
`<meta http-equiv="Content-Security-Policy">` antes de insertar el marcado
de la ruta, sin `unsafe-inline` ni `unsafe-eval`, y con los sumideros de
scripts del DOM protegidos por la política Trusted Types `aether`.

## Endpoints de acciones de backend y gRPC (`endpoints`)

`Aether.serverAction(url, ...)` y `<form onSubmit>` envían JSON mediante
HTTP de forma predeterminada. Configura el enrutamiento HTTP o gRPC por
ruta en `aether_app_config.json`:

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

*   **Transporte gRPC**: Omite `grpc_service` y `grpc_method` para apuntar
    a `aetherux.protocol.AetherActionService/SubmitAction`. Las apps
    móviles pueden conectar un canal nativo (`AetherGrpc.transport` en
    Android, `AetherEnvironment.shared.grpcTransport` en iOS) o recurrir a
    gRPC-Web; los navegadores cargan de forma diferida el complemento
    `grpc` (`application/grpc-web+proto`; expón `grpc-status` y
    `grpc-message` en CORS).
*   **Diagnósticos**: `AE2108` rechaza nombres de acción simples sin ruta;
    `AE2109` señala bloques `endpoints` mal formados; `AE2110` rechaza gRPC
    con `multipart/form-data`; `AE2112` advierte cuando `<form action>` de
    HTML se resuelve en gRPC web.

## Canales pub/sub SSE en tiempo real

Suscribe cualquier pantalla a canales con nombre mediante
`@Screen(channels = ["matches/101"])` en Compose, SwiftUI y Flutter, o
`export const metadata = { channels: ["matches/101"] }` en JSX:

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

Publica deltas de estado o actualizaciones de subárboles desde cualquier
servicio de backend:

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{"event":"state_delta","dynamic_state":{"scoreHome":2,"scoreAway":1}}'
```

## FFI nativo en proceso y adaptadores de host {#in-process-native-ffi-and-host-adapters}

Los servicios en C++, Java, Go y Rust pueden enlazar el motor de Aether
directamente mediante los encabezados de C en `protocol/include/aether/`
(`aether/aether.h`, `aether/aether_config.h`) sin IPC de red:

*   **Tabla virtual `AetherConfigHooks`**: Inyecta callbacks del host
    (`is_feature_enabled`, `get_int_flag`, `increment_counter`,
    `record_latency_us`) que reciben un puntero opaco
    `AetherRequestHandle*` por solicitud sin asignaciones adicionales en el
    heap.
*   **Seguridad en producción**: Cada límite C-ABI y JNI envuelve las
    llamadas en `catch_unwind`, dirige las asignaciones a través de
    `malloc` y `free` del host, limita las arenas por solicitud (`1 MB` de
    forma predeterminada, devolviendo `AETHER_RESOURCE_EXHAUSTED`) y
    recurre a paquetes estáticos precompilados si el JIT está
    deshabilitado.

## Inserciones de MCP Apps {#mcp-app-embeds}

Configura servidores MCP ascendentes de HTTP transmisible bajo `mcp` y
otorga confianza de reenvío de permisos en `sandbox.trusted_embeds` (los
tokens portadores se leen desde variables de entorno
`AETHER_MCP_CREDENTIAL_<NAME>`, nunca desde archivos de configuración; las
cookies del usuario y los encabezados `Authorization` nunca se reenvían al
servidor ascendente):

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

Los recursos HTML enviados mediante proxy se sirven en
`/_aether/api/v1/mcp_apps/resource` con `sandbox allow-scripts` y listas de
dominios `_meta.ui.csp` saneadas (tamaño máximo de recurso de `8 MiB`).

## Siguientes pasos

*   Aloja paquetes estáticos detrás de una CDN en
    [Desplegar en CDN y hosts estáticos](production).
*   Configura verificadores de sesión en [Autenticación](auth).
*   Enruta variantes A/B mediante `X-Aether-Variant` en
    [Ejecutar experimentos](experimentation).
