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
title: "Transmitir superficies A2UI en vivo"
sidebar_title: "Transmitir superficies A2UI en vivo"
description: "Compila y transmite superficies A2UI Express (.a2ui) y A2UI v1.0 JSON y JSONL desde un agente directamente en apps nativas de Android, iOS, Web, Flutter y React Native."
tags: [a2ui, genui, streaming, agents, mcp, usetool]
layout: "default"
---

Transmite respuestas A2UI generadas por modelos directamente en vistas
nativas de Jetpack Compose, SwiftUI, HTML, Flutter y React Native mediante
`AetherHost`. Aether compila tanto JSON estándar de A2UI v1.0 como A2UI
Express compacto (`.a2ui`) en el servidor y aplica parches solo a los nodos
modificados por la red dentro de un sandbox.

![La misma tarjeta de reserva de restaurante booking.a2ui.json renderizada de forma nativa lado a lado en Android Jetpack Compose, iOS SwiftUI y HTML semántico en la web](/images/docs/native_embed_platforms.png)

## Antes de comenzar

*   Integra `AetherHost` (o `<aether-host>` en la web) en tu app host.
    Consulta [Integrar IU generada por IA](quickstart).
*   Incluye el endpoint de tu servidor en `sandbox.allowed_rpc` dentro de
    `aether_app_config.json` (por ejemplo, `"/api/a2ui"`) para que los
    botones de agentes no confiables puedan despachar acciones al servidor
    de forma segura.

## Elige un formato de IU para agentes

Aether compila tres formatos de autoría al mismo protocolo de red nativo:

| Formato | Consumo de tokens | Cuándo usarlo |
| :--- | :--- | :--- |
| **A2UI Express (`.a2ui`)** | 51% menos tokens y 77% menos líneas que A2UI JSON | Transmite tarjetas, formularios y modales de baja latencia desde un LLM cuando importan el costo de tokens de salida y el tiempo hasta el primer fotograma. Se convierte sin pérdida hacia y desde A2UI v1.0 JSON. |
| **A2UI JSON y JSONL (`.a2ui.json`, `.a2ui.jsonl`)** | Sobre de red estándar de A2UI v1.0 | Interopera directamente con agentes, servidores de herramientas y buses de mensajes existentes de [A2UI v1.0](https://a2ui.org). |
| **Compose, SwiftUI, JSX o Flutter** | Alrededor de un 36% menos de tokens que la IU con estilos | Crea pantallas que requieran estilos personalizados, comprensiones de listas, puntos de interrupción responsivos, dibujo en lienzo 2D o estado de cliente personalizado. |

## Reduce los tokens de salida del agente con A2UI Express

El formato A2UI JSON estándar aplana cada widget en una lista de adyacencia
de ID, objetos contenedores anidados y enlaces de validación explícitos. A2UI
Express (`.a2ui`) conserva el mismo modelo de datos reactivo (`~data`) y el
árbol de componentes (`~view`) en una sintaxis compacta y apta para
streaming.

=== "A2UI Express (.a2ui)"

```html
<a2ui surface="booking">
~data
restaurant = "Osteria Mozza"
party_size = "2"
date = "2026-07-14"
~view
<Card>
  <Column gap="md">
    <Text variant="h2">Reserve a table at {restaurant}</Text>
    <TextField label="Party size" bind="party_size" />
    <DateTimeInput label="Date" bind="date" />
    <Button variant="primary" onClick="submit_booking">
      Confirm for {party_size} guests
    </Button>
  </Column>
</Card>
</a2ui>
```

=== "A2UI v1.0 JSON (.a2ui.json)"

```json
[
  {
    "version": "v1.0",
    "createSurface": {
      "surfaceId": "booking",
      "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"
    }
  },
  {
    "version": "v1.0",
    "updateDataModel": {
      "surfaceId": "booking",
      "path": "/",
      "value": {
        "restaurant": "Osteria Mozza",
        "party_size": "2",
        "date": "2026-07-14"
      }
    }
  },
  {
    "version": "v1.0",
    "updateComponents": {
      "surfaceId": "booking",
      "components": [
        { "id": "root", "component": "Card", "child": "col" },
        {
          "id": "col",
          "component": "Column",
          "children": ["heading", "guests", "date", "confirm"]
        },
        {
          "id": "heading",
          "component": "Text",
          "variant": "h2",
          "text": { "@call": "formatString", "args": { "value": "Reserve a table at ${/restaurant}" } }
        },
        { "id": "guests", "component": "TextField", "label": "Party size", "value": { "@path": "/party_size" } },
        { "id": "date", "component": "DateTimeInput", "label": "Date", "value": { "@path": "/date" } },
        {
          "id": "confirm",
          "component": "Button",
          "variant": "primary",
          "child": "confirm_label",
          "action": { "event": { "name": "submit_booking" } }
        },
        {
          "id": "confirm_label",
          "component": "Text",
          "text": { "@call": "formatString", "args": { "value": "Confirm for ${/party_size} guests" } }
        }
      ]
    }
  }
]
```

Aether convierte sin pérdida entre `.a2ui` y A2UI v1.0 JSON, por lo que
puedes indicar a tu modelo que genere A2UI Express compacto mientras
intercambias A2UI v1.0 JSON estándar por la red.

## Transmite fragmentos incrementales en `AetherHost`

Cuando un agente de backend transmite fragmentos `.a2ui` o `.a2ui.jsonl`
mediante Server-Sent Events (SSE) o WebSockets, Aether compila cada
fragmento de forma incremental y envía únicamente los nodos modificados y
los deltas de estado al `AetherHost` montado:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as Flujo del agente
    participant Srv as Compilador de streaming de Aether
    participant UI as AetherHost
    LLM->>Srv: Transmite fragmento .a2ui o JSONL
    Srv->>Srv: Compila fragmento + calcula diff del diseño
    Srv-->>UI: Actualizaciones incrementales de IU y estado (sandbox.a2ui.*)
    UI->>Srv: El usuario toca Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: Sobre de acción de cliente A2UI v1.0
```

En el servidor, pasa los fragmentos entrantes del modelo a
`aether_a2ui_compiler::session::Session` y serializa los deltas
incrementales de `LayoutResponse` (o `ActionResponse`) de vuelta a los
clientes conectados:

```rust
use aether_a2ui_compiler::session::Session;
use aether_a2ui_compiler::ACTION_URL;
use aether_common::DiagnosticSink;
use aether_server_lib::protobuf::Serialize as _;

let mut session = Session::new("/booking").with_action_url(ACTION_URL);
let mut sink = DiagnosticSink::new();
for chunk in llm_token_stream {
    if let Some(update) = session.push(&chunk, &mut sink) {
        let bytes = update.incremental_response().serialize()?;
        tx.send(bytes.to_vec()).await?;
    }
}
```

Las superficies en streaming aplican dos garantías en tiempo de ejecución en
todas las plataformas:

*   **Aislamiento de estado en sandbox**: Los datos de la superficie se
    enlazan bajo `sandbox.a2ui.<surfaceId>`, donde las rutas de agentes no
    confiables pueden escribir de forma segura y que Aether purga
    automáticamente al navegar.
*   **Aplicación nativa incremental de parches**: Solo los nodos y valores
    de estado modificados cruzan la red, lo que preserva las animaciones, el
    foco de entrada y la posición de desplazamiento en Android, iOS, Web y
    Flutter.

## Expón herramientas de pantalla e integra MCP Apps

Aether admite interacción con agentes en ambas direcciones:

*   **Exponer acciones de pantalla con `useTool`**: Declara
    `useTool("apply_coupon", { description, parameters, execute })` (o
    vincula `form: "<form_id>"`) para que los agentes del navegador y del
    sistema operativo puedan invocar acciones de pantalla en Android
    (`AgentTools` y AppFunctions opcionales), iOS (`Intents` y App Intents),
    Web (WebMCP) y Flutter (`AgentToolBridge`). En rutas no confiables, las
    herramientas marcadas con `consequential: true` requieren un `<form>`
    vinculado sin `autoSubmit` (`AE1099`) para que una persona confirme la
    acción.
*   **Integrar MCP Apps con `<McpApp>`**: Renderiza recursos interactivos
    `ui://` de MCP App en línea dentro de `<Suspense>` y `<ErrorBoundary>`
    usando `<McpApp uri="ui://server/resource" input={{...}} />` (con
    `onToolCall` opcional). Exportar
    `export const mcpApp = { uri: "ui://..." }` publica una ruta de Aether
    como un recurso de MCP App aislado en sandbox en Android, iOS, Web y
    Flutter. Consulta
    [Integrar en la web](web#publish-a-screen-as-an-mcp-app) para ver el
    formato del manifiesto y la API del puente invitado.

## Próximos pasos

*   Explora la demostración ejecutable Restaurant Finder de A2UI en
    [`apps/aether_a2ui/README.md`](https://github.com/google/aetherux/blob/main/apps/aether_a2ui/README.md).
*   Integra `AetherHost` en [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter) o [React Native](react_native).
*   Empaqueta rutas `.a2ui` estáticas dentro de una app independiente en
    [Crear y previsualizar una app](multiplatform_apps).
