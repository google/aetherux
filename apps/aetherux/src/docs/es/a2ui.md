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
title: "A2UI y transmisión de agentes en vivo"
sidebar_title: "A2UI"
description: "Compila y transmite superficies de agentes A2UI (.a2ui, .a2ui.json y .a2ui.jsonl) hacia IU nativa en Android, iOS, Web y Flutter."
tags: [a2ui, streaming, agents, mcp, generative-ui]
layout: "default"
---

Aether compila de forma nativa **[A2UI](https://a2ui.org)** (**v1.0** y **v0.9**
en JSON y JSONL, además del formato compacto **A2UI Express** `.a2ui`) en
árboles deterministas de diseño de IU y actualizaciones incrementales de IU, de
modo que los agentes de IA de backend pueden transmitir formularios, tarjetas,
listas y modales interactivos en **Android, iOS, Web y Flutter** sin distribuir
un SDK de cliente de A2UI por separado.

## Elige entre A2UI Express, A2UI JSON y los dialectos completos

En la siguiente tabla se comparan los formatos de IU para agentes de Aether:

| Formato             | Consumo de tokens        | Cuándo usarlo             |
| :------------------ | :----------------------- | :------------------------ |
| **A2UI Express      | **51% menos tokens** y   | Transmitir tarjetas,      |
: (`.a2ui`)**         : **77% menos líneas** que : formularios y modales de  :
:                     : A2UI JSON                : baja latencia desde un    :
:                     :                          : LLM cuando el costo de    :
:                     :                          : tokens de salida y el     :
:                     :                          : tiempo hasta el primer    :
:                     :                          : fotograma son             :
:                     :                          : prioritarios. Se          :
:                     :                          : convierte sin pérdida     :
:                     :                          : hacia y desde A2UI v1.0   :
:                     :                          : JSON.                     :
| **A2UI JSON / JSONL | Sobre de red estándar de | Interoperar directamente  |
: (`.a2ui.json`,      : A2UI v1.0                : con agentes, servidores   :
: `.a2ui.jsonl`)**    :                          : de herramientas y buses   :
:                     :                          : de mensajes existentes de :
:                     :                          : [A2UI                     :
:                     :                          : v1.0](https\://a2ui.org). :
| **Compose, SwiftUI, | ~36% menos tokens que la | Crear pantallas que       |
: JSX o Flutter**     : IU estilizada            : necesitan estilos         :
:                     :                          : personalizados,           :
:                     :                          : comprensiones             :
:                     :                          : `map`/`filter`, puntos de :
:                     :                          : corte adaptables,         :
:                     :                          : `<Canvas>` 2D o lógica    :
:                     :                          : personalizada en el       :
:                     :                          : cliente. Consulta         :
:                     :                          : [Generación de código con :
:                     :                          : IA](ai_codegen).          :

## Reduce la salida de tokens del agente en un 51% con A2UI Express

El formato JSON estándar de A2UI aplana cada widget en una lista de adyacencia
de identificadores, objetos contenedores anidados y enlaces de validación
extensos. **A2UI Express** (`.a2ui`) expresa exactamente la misma semántica de
A2UI v1.0 mediante un preámbulo opcional `~data` y un árbol anidado `~view`:

\=== "A2UI Express (.a2ui)"

```text
~data
/guestName: ""
/email: ""
/partySize: 2

~view
Card() {
  Column() {
    Text("Reserve a Table", h2)
    TextField("Guest Name", $/guestName, checks=[
      check(required($/guestName), "Name is required")
    ])
    TextField("Email", $/email, checks=[
      check(required($/email), "Email is required"),
      check(email($/email), "Enter a valid email")
    ])
    Slider("Party Size", 1, 12, $/partySize)
    Button("Confirm Reservation", variant="primary",
      checks=[check(required($/guestName), ""), check(email($/email), "")],
      action=event("book_table", {
        guestName: $/guestName,
        email: $/email,
        partySize: $/partySize
      })
    )
  }
}
```

\=== "JSON equivalente de A2UI v1.0 (.a2ui.json)"

```json
{
  "version": "v1.0",
  "messages": [
    {
      "createSurface": {
        "surfaceId": "main",
        "root": "card_1",
        "dataModel": {
          "guestName": "",
          "email": "",
          "partySize": 2
        },
        "components": [
          { "id": "card_1", "type": "Card", "child": "col_1" },
          {
            "id": "col_1",
            "type": "Column",
            "children": ["title_1", "name_1", "email_1", "party_1", "btn_1"]
          },
          { "id": "title_1", "type": "Text", "text": "## Reserve a Table" },
          {
            "id": "name_1",
            "type": "TextField",
            "label": "Guest Name",
            "value": { "@path": "/guestName" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/guestName" } } },
                "message": "Name is required"
              }
            ]
          },
          {
            "id": "email_1",
            "type": "TextField",
            "label": "Email",
            "value": { "@path": "/email" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/email" } } },
                "message": "Email is required"
              },
              {
                "condition": { "call": "email", "args": { "value": { "@path": "/email" } } },
                "message": "Enter a valid email"
              }
            ]
          },
          {
            "id": "party_1",
            "type": "Slider",
            "label": "Party Size",
            "min": 1,
            "max": 12,
            "value": { "@path": "/partySize" }
          },
          {
            "id": "btn_1",
            "type": "Button",
            "label": "Confirm Reservation",
            "variant": "primary",
            "action": {
              "event": {
                "name": "book_table",
                "context": {
                  "guestName": { "@path": "/guestName" },
                  "email": { "@path": "/email" },
                  "partySize": { "@path": "/partySize" }
                }
              }
            }
          }
        ]
      }
    }
  ]
}
```

Aether ofrece conversión de ida y vuelta sin pérdida entre `.a2ui` y A2UI v1.0
JSON, por lo que puedes pedirle salidas a tu LLM en el formato compacto A2UI
Express mientras intercambias A2UI v1.0 JSON estándar por la red si lo
necesitas.

## Transmite fragmentos de agentes en vivo

Cuando un LLM transmite una respuesta A2UI mediante Server-Sent Events (SSE) o
WebSockets, Aether compila cada fragmento entrante de forma incremental y
calcula las diferencias de la superficie actualizada frente al fotograma
anterior:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as Flujo de agente / LLM
    participant Srv as Compilador en transmisión de Aether
    participant UI as AetherHost
    LLM->>Srv: Transmite fragmento .a2ui o JSONL
    Srv->>Srv: Compila fragmento + calcula diferencias del diseño
    Srv-->>UI: Actualizaciones incrementales de IU y estado (sandbox.a2ui.*)
    UI->>Srv: El usuario toca Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: Sobre de acción del cliente A2UI v1.0
```

*   **Aislamiento de estado en entorno aislado**: los datos de la superficie se
    enlazan bajo `sandbox.a2ui.<surfaceId>`, donde las rutas de agentes que no
    son de confianza pueden escribir de forma segura y que Aether purga
    automáticamente al navegar.
*   **Aplicación incremental de parches nativos**: solo los nodos modificados y
    los valores de estado viajan por la red, lo que mantiene intactos las
    animaciones, el foco y la posición de desplazamiento en **Android, iOS, Web
    y Flutter**.

## Expón herramientas de IU (`useTool`) e integra `<McpApp>`

Aether conecta la IU para agentes en ambas direcciones: los agentes pueden
renderizar IU mediante A2UI y las pantallas de Aether pueden exponer
herramientas o alojar MCP Apps integradas:

*   **Ofrece acciones de pantalla a los agentes (`useTool`)**: declara
    `useTool("apply_coupon", { description: "...", parameters: { ... }, execute:
    (args) => ... })` (o enlaza `form: "<form_id>"`) para que los agentes del
    navegador y del sistema operativo puedan invocar acciones de pantalla en
    **Android** (`AgentTools` y AppFunctions opcional), **iOS** (`Intents` y App
    Intents), **Web** (WebMCP) y **Flutter** (`AgentToolBridge`). En rutas que
    no son de confianza, las herramientas marcadas con `consequential: true`
    requieren un `<form>` vinculado sin `autoSubmit` (`AE1099`) para que una
    persona confirme la acción.
*   **Integra MCP Apps (`<McpApp>`)**: renderiza recursos interactivos `ui://`
    de MCP Apps en línea con `<McpApp uri="ui://server/resource" input={{...}}
    onToolCall={(e) => ...} />` envuelto en `<Suspense>` y `<ErrorBoundary>`. Al
    publicar `export const mcpApp = { uri: "ui://..." }` en una ruta de Aether,
    esta se renderiza de forma nativa dentro de un entorno aislado de invitado
    en **Android, iOS, Web y Flutter**.

## Empaqueta rutas estáticas de A2UI en `src/`

También puedes colocar archivos `.a2ui`, `.a2ui.json` o `.a2ui.jsonl`
directamente dentro de `src/` junto con rutas `.kt`, `.swift`, `.tsx`, `.dart` y
`.md`:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── dining/
        └── reserve.a2ui
```

Ejecuta `bin/aether dev` o `bin/aether build`: Aether detecta y compila cada
ruta A2UI automáticamente, y todo proyecto generado incluye
`.agents/skills/aether_a2ui/SKILL.md` para que los agentes de programación
conozcan la gramática exacta de A2UI Express desde el primer momento.
