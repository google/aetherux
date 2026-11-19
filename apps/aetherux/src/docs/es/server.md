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
title: "Orquestación del servidor"
layout: "default"
---

Puedes compilar diseños de Aether de forma anticipada (AOT) para alojamiento estático o servirlos dinámicamente justo a tiempo (JIT) desde el servidor de Aether o mediante servicios de backend en el mismo proceso.

## Modos del servidor

Aether ofrece configuraciones de servidor independientes para el desarrollo local y el servicio en producción.

### Servidor de desarrollo

El servidor de desarrollo incluye recarga en vivo y herramientas de inspección interactivas:

*   Inicia el servidor HTTP local en Rust en `http://localhost:8080` con
    compilación en proceso de Compose, SwiftUI, JSX, Flutter y Markdown.
* Supervisa los archivos de código fuente y transmite actualizaciones en vivo de la IU y del estado mediante Server-Sent Events (SSE).
* Sirve el entorno de trabajo **Aether Studio** en `/_aether/studio`.
* Muestra en la terminal un código QR y una dirección LAN para realizar pruebas en dispositivos móviles físicos.

Usa los siguientes objetivos de `make` para administrar el servidor de desarrollo:

```bash
make dev        # Start development server
make status     # Check server status
make restart    # Restart development server
make stop       # Stop background server
```

### Servidor de producción

El servidor de producción está optimizado para ofrecer baja latencia:

* Ejecuta el binario de lanzamiento con almacenamiento en caché de diseños en memoria.
* Sirve cargas útiles binarias de la interfaz para clientes móviles y páginas HTML con SSR para clientes web.
* Desactiva los endpoints exclusivos de desarrollo de Studio y de transmisión de registros.

Inicia el servidor de producción con el siguiente comando:

```bash
make server
```

## Modelos de servicio

Puedes desplegar Aether mediante tres modelos de servicio según los requisitos de tu aplicación:

```text
               ┌──────────────────────┐
               │ Static CDN Mode      │  -> Prebuilt UI bundle / .html on Cloud Storage / CDN
               ├──────────────────────┤
Aether Serving │ Rust Native Server   │  -> Dynamic SSR, UI payloads, and SSE streaming
               ├──────────────────────┤
               │ Native In-Process FFI│  -> C++ / Go / Java / Rust services compile directly
               └──────────────────────┘
```

1. **Modo CDN estático (recomendado para contenido y documentación)**: precompila todas las rutas en artefactos estáticos HTML, scripts de ruta y cargas útiles nativas alojados en almacenamiento de objetos detrás de una CDN.
2. **Servidor Rust (recomendado para aplicaciones web y móviles dinámicas)**: ejecuta el servidor HTTP/2 de Aether para servir rutas dinámicas y enviar actualizaciones de canales en tiempo real mediante SSE.
3. **FFI nativa en el proceso (para backends en C++, Go, Java y Rust)**: integra el motor de Aether directamente dentro de los servicios de backend existentes mediante una C-ABI sin sobrecarga de IPC de red.

## FFI nativa en el proceso y adaptadores de host

Los servicios de backend escritos en C++, Java (JNI), Go o Rust pueden integrar el motor principal de Aether en el mismo proceso utilizando los encabezados C-ABI en `protocol/include/aether/`:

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

### Inversión de control con `AetherConfigHooks`

El motor principal de Aether no depende de SDK de configuración ni de telemetría específicos de ningún proveedor. En su lugar, las aplicaciones host pasan sus propias retrollamadas (callbacks) de infraestructura (para marcas de funciones, límites dinámicos y métricas) a través de la tabla virtual (vtable) C-ABI `AetherConfigHooks` definida en `aether/aether_config.h`:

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

### Paso de contexto por solicitud

Al transcodificar una pantalla, el servicio host puede pasar un puntero opaco por solicitud (`AetherRequestHandle*`, como el contexto de la solicitud RPC activa). El motor reenvía este puntero a cada retrollamada de `AetherConfigHooks` sin asignaciones adicionales en el heap, lo que permite evaluar experimentos y propagar trazas en el ámbito de cada solicitud.

### Garantías de seguridad en producción para la integración en el host

1. **Contención de pánicos**: cada límite de C-ABI y JNI está envuelto en `catch_unwind`. Los pánicos de Rust se capturan y se traducen en códigos de error estructurados `AetherStatus` en lugar de abortar el proceso host.
2. **Integración con el asignador del host**: las asignaciones de memoria se enrutan a través de las funciones estándar `malloc` y `free` de C, integrándose con el asignador del proceso host (como `jemalloc`, `tcmalloc` o `mimalloc`) para una contabilidad precisa de la memoria.
3. **Cuotas de memoria por solicitud**: las arenas de memoria aplican límites de asignación por solicitud (1 MB de forma predeterminada) y rechazan las solicitudes que exceden el tamaño con `AETHER_RESOURCE_EXHAUSTED`.
4. **Respaldo con paquetes estáticos**: si una marca de desactivación (killswitch) deshabilita la transcodificación JIT dinámica o si se produce un error, el motor recurre a servir paquetes estáticos precompilados.

## Endpoints HTTP

El servidor de Aether expone los siguientes endpoints para el renderizado de rutas, suscripciones en tiempo real y diagnósticos de desarrollo:

| Endpoint | Formato | `Content-Type` | Propósito |
| :--- | :--- | :--- | :--- |
| `GET /{route}` | HTML | `text/html` | Sirve la página HTML de la ruta para cargas iniciales de documentos y navegaciones SPA. Consulta [Transporte de rutas](#route-transport). |
| `GET /_aether/scripts/routes/{route}.{hash}.js` | Módulo ES | `text/javascript` | Sirve el script de ruta direccionado por contenido. Los hashes desconocidos devuelven `404`. |
| `GET /{route}?format=binary` | Binario | `application/octet-stream` | Sirve cargas útiles binarias de la interfaz para clientes Android e iOS (también `Accept: application/octet-stream`). |
| `POST /_aether/api/v1/publish?channel={name}` | JSON | `application/json` | Publica actualizaciones de diseño o deltas de estado para los suscriptores activos del canal. |
| `GET /_aether/api/v1/subscribe?channel={name}` | Server-Sent Events | `text/event-stream` | Transmite actualizaciones en tiempo real de los canales solicitados a los clientes conectados. |
| `GET /_aether/api/dev/node_metrics?route={route}` | JSON | `application/json` | *(Solo desarrollo)* Devuelve el recuento de nodos, la profundidad del árbol y las métricas de estilo de la ruta. |
| `POST /_aether/api/dev/csp-report` | Informe CSP | `application/csp-report`, `application/reports+json` | *(Solo desarrollo)* Registra informes de infracciones de la Política de seguridad de contenido (CSP). |
| `GET /_aether/api/dev/logs` | JSON, texto o Markdown | `application/json`, `text/plain`, `text/markdown` | *(Solo desarrollo)* Consulta los registros en búfer del entorno de ejecución del cliente y del servidor (`format=terminal`, `json` o `ai`). |
| `GET /_aether/api/dev/logs/stream` | Server-Sent Events | `text/event-stream` | *(Solo desarrollo)* Transmite en vivo los registros del cliente y del servidor. |
| `POST /_aether/api/dev/logs/clear` | JSON | `application/json` | *(Solo desarrollo)* Borra el búfer de registros de desarrollo en memoria. |

### Transporte de rutas

En la Web, cada ruta utiliza un transporte unificado de HTML más script de módulo:

* **Navegaciones de documento completo** (`Sec-Fetch-Dest: document` o `iframe`): reciben la página HTML con el script de la ruta integrado en línea para que la primera carga no requiera un viaje de ida y vuelta adicional para obtener el script.
* **Navegaciones SPA** (cualquier otro `Sec-Fetch-Dest`): reciben la página HTML con una referencia externa al script de la ruta (`/_aether/scripts/routes/{route}.{hash}.js`) y un encabezado `Link: <...>; rel=modulepreload` para que el navegador comience a descargar el script de inmediato. Estas respuestas incluyen `Vary: Sec-Fetch-Dest`.
* **Rutas no confiables**: también emiten un paquete `{route}.{hash}.sandbox.js` que se carga únicamente dentro del iframe aislado de sandbox.
* **Encabezados de caché**: cada respuesta de ruta incluye un `ETag` con sal (que devuelve `304 Not Modified` ante `If-None-Match`), `X-Aether-Route` y `X-Aether-Trust`.

### Política de seguridad de contenido

Cada página web de Aether aplica una estricta Política de seguridad de contenido (CSP) basada en hashes:

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

* **Cálculo de hashes en compilación y SSR**: al ensamblar una página, el SSR calcula los hashes SHA-256 de los scripts en línea que emite el framework y escribe `<meta http-equiv="Content-Security-Policy">` inmediatamente después de `<meta charset>`. El contenido de la ruta se inserta después, de modo que el marcado de la ruta del usuario nunca puede inyectar hashes adicionales en la política.
* **Encabezado de respuesta HTTP**: el servidor de Aether envía la misma política en el encabezado de respuesta `Content-Security-Policy`.
* **Sin `unsafe-inline` ni `unsafe-eval`**: todos los scripts externos deben provenir de `'self'` o de un origen declarado explícitamente en un mapa de importación de complementos (`web.plugins.<name>.imports` en `aether_app_config.json`).
* **Trusted Types**: todos los destinos de scripts del DOM en el entorno de ejecución web pasan por la política de Trusted Types `aether`, que solo permite URL de scripts del mismo origen.
* **Informes CSP en desarrollo**: en el modo de desarrollo, el servidor añade `report-uri /_aether/api/dev/csp-report` para registrar cualquier infracción de CSP en la consola de Studio y en `bin/aether logs`.

## Endpoints de acciones del servidor

`Aether.serverAction(url, ...)`, `http.post(...)` en Flutter y `<form onSubmit>`
envían solicitudes a los endpoints de backend de tu aplicación en lugar de al
servidor de diseños de Aether. De forma predeterminada, las acciones envían JSON
mediante HTTP `POST` en todas las plataformas. Para enrutar endpoints
específicos a través de gRPC o gRPC-Web, configura el bloque `endpoints` en
`aether_app_config.json`:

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

El compilador evalúa cada URL de acción en tiempo de compilación buscando primero una coincidencia exacta de ruta, luego la coincidencia de prefijo `*` más larga y, por último, `default`. Si una ruta gRPC omite `grpc_service` y `grpc_method`, utiliza de forma predeterminada `aetherux.protocol.AetherActionService/SubmitAction` (`protocol/action_service.proto`) y pasa la URL de la acción en `FormData.action`.

Para obtener detalles sobre cómo se asignan las cargas útiles JSON a las actualizaciones de estado y entidades, consulta [Estado y reactividad](state#request-and-response-encoding).

### gRPC en dispositivos móviles y en la Web

* **Android e iOS**: las aplicaciones host con un canal gRPC existente pueden registrar un `AetherGrpcTransport` (`AetherGrpc.transport` en Android, `AetherEnvironment.shared.grpcTransport` en iOS). Si no se registra ningún transporte personalizado, el SDK móvil envía gRPC-Web (`application/grpc-web+proto`) a través de su cliente HTTP estándar.
* **Web**: los endpoints configurados con `"web": "grpc"` usan el códec de carga diferida `plugins/grpc.js` para enviar `POST {origin}{grpc_path}` con `Content-Type: application/grpc-web+proto`, `X-Grpc-Web: 1`, `X-Aether-Platform: web`, `X-Aether-Rollback-Id` y `grpc-timeout`.

Al llamar a un endpoint gRPC-Web de origen cruzado (cross-origin) desde un navegador, configura la política CORS del backend para permitir los encabezados de solicitud de gRPC-Web y exponer los trailers de estado:

```text
Access-Control-Allow-Origin: https://app.example.com
Access-Control-Allow-Methods: POST
Access-Control-Allow-Headers: content-type, x-grpc-web, x-aether-rollback-id, x-aether-platform, grpc-timeout
Access-Control-Expose-Headers: grpc-status, grpc-message
```

### Diagnósticos del compilador para endpoints

El compilador valida la configuración de `endpoints` y las URL de acciones en tiempo de compilación, y emite los siguientes diagnósticos cuando detecta errores de configuración:

| Código | Gravedad | Condición |
| :--- | :--- | :--- |
| `AE2108` | Error | La URL de la acción es un identificador simple (como `"checkout"`) en lugar de una ruta relativa `/path` o una URL `https://`. |
| `AE2109` | Error | El bloque `endpoints` no es válido (transporte desconocido, solo se especificó uno entre `grpc_service` y `grpc_method`, una ruta bajo `/_aether/` o un `origin` que no es HTTPS). |
| `AE2110` | Error | Una URL de acción se resuelve como gRPC pero especifica codificación `multipart/form-data`. |
| `AE2112` | Advertencia | Un atributo HTML nativo `<form action>` se resuelve como gRPC en la Web; el atributo se descarta en favor de `onSubmit`. |

## Push del servidor (canales pub/sub)

Aether admite actualizaciones de IU y de estado enviadas por el servidor en tiempo real mediante Server-Sent Events (SSE). Los servicios de backend publican actualizaciones en canales con nombre, y las pantallas activas suscritas a esos canales se actualizan en el lugar sin necesidad de realizar sondeos (polling).

### Publicar actualizaciones en un canal

Envía una solicitud HTTP `POST` a `/_aether/api/v1/publish?channel=<name>` para transmitir una actualización a todos los clientes suscritos a ese canal:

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

Puedes publicar tres tipos de cargas útiles en un canal:

1. **Actualizaciones de estado**: diccionarios de clave-valor u operaciones de parche `state_delta` que actualizan en el lugar los nodos de la IU vinculados.
2. **Actualizaciones de diseño de subárboles**: subárboles de la IU actualizados e identificados por el ID del nodo.
3. **Respuestas de pantalla completa**: cargas útiles completas `LayoutResponse` que contienen estilos, estados y árboles de diseño actualizados.

### Suscribir una pantalla a canales

Declara el parámetro `channels` en `@Screen(channels = [...])` en Compose,
`@Screen(channels: [...])` en SwiftUI y Dart, o `<Screen>` en JSX. Los entornos de ejecución del cliente
abren y administran automáticamente la suscripción SSE mientras la pantalla está
activa:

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

## Configuración del servidor

Configura el host, el puerto, los certificados TLS y los ajustes de compresión en el bloque `server` de `aether_app_config.json`:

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

* **HTTP/2 en texto plano (`h2c`)**: habilitado de forma predeterminada en el puerto principal (`8080`) con negociación automática para navegadores HTTP/1.1 y clientes móviles HTTP/2 multiplexados.
* **Negociación de configuración regional**: el bloque `i18n` en `aether_app_config.json` controla qué configuraciones regionales negocia el servidor a partir de prefijos de URL, `?lang=`, la cookie `ae_locale` y `Accept-Language`. Consulta [Internacionalización](i18n#locale-negotiation).
* **TLS independiente (HTTPS)**: establece `"tls.enabled": true` con las rutas del certificado y de la clave, o pasa `--tls`, `--cert-file <path>`, `--key-file <path>` y `--tls-port <port>` en la línea de comandos.
