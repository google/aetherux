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
title: "A2UI and live agent streaming"
sidebar_title: "A2UI"
description: "Compile and stream A2UI (.a2ui, .a2ui.json, and .a2ui.jsonl) agent surfaces into native UI across Android, iOS, Web, and Flutter."
tags: [a2ui, streaming, agents, mcp, generative-ui]
layout: "default"
---

Aether natively compiles **[A2UI](https://a2ui.org)** (**v1.0** and **v0.9**
JSON and JSONL, plus compact **A2UI Express** `.a2ui`) into deterministic UI
layout trees and incremental UI updates—so backend AI agents can stream
interactive forms, cards, lists, and modals on **Android, iOS, Web, and
Flutter** without shipping a separate A2UI client SDK.

## Choose between A2UI Express, A2UI JSON, and full dialects

The following table compares Aether's agentic UI formats:

| Format              | Token footprint          | When to use              |
| :------------------ | :----------------------- | :----------------------- |
| **A2UI Express      | **51% fewer tokens** and | Streaming low-latency    |
: (`.a2ui`)**         : **77% fewer lines** than : cards, forms, and modals :
:                     : A2UI JSON                : from an LLM where output :
:                     :                          : token cost and           :
:                     :                          : time-to-first-frame      :
:                     :                          : matter most. Converts    :
:                     :                          : losslessly to and from   :
:                     :                          : A2UI v1.0 JSON.          :
| **A2UI JSON / JSONL | Standard A2UI v1.0 wire  | Interoperating directly  |
: (`.a2ui.json`,      : envelope                 : with existing [A2UI      :
: `.a2ui.jsonl`)**    :                          : v1.0](https\://a2ui.org) :
:                     :                          : agents, tool servers,    :
:                     :                          : and message buses.       :
| **Compose, SwiftUI, | ~36% fewer tokens than   | Authoring screens that   |
: JSX, or Flutter**   : styled UI                : need custom styling,     :
:                     :                          : `map`/`filter`           :
:                     :                          : comprehensions,          :
:                     :                          : responsive breakpoints,  :
:                     :                          : 2D `<Canvas>`, or custom :
:                     :                          : client logic. See [AI    :
:                     :                          : code                     :
:                     :                          : generation](ai_codegen). :

## Cut agent token output by 51% with A2UI Express

Standard A2UI JSON flattens every widget into an adjacency list of IDs, nested
wrapper objects, and verbose validation bindings. **A2UI Express** (`.a2ui`)
expresses the exact same A2UI v1.0 semantics using an optional `~data` preamble
and a nested `~view` tree:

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

\=== "Equivalent A2UI v1.0 JSON (.a2ui.json)"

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

Aether provides lossless round-trip conversion between `.a2ui` and A2UI v1.0
JSON, so you can prompt your LLM in compact A2UI Express while exchanging
standard A2UI v1.0 JSON on the wire if needed.

## Stream live agent chunks

When an LLM streams an A2UI response over Server-Sent Events (SSE) or
WebSockets, Aether compiles each incoming chunk incrementally and diffs the
updated surface against the previous frame:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as Agent / LLM stream
    participant Srv as Aether streaming compiler
    participant UI as AetherHost
    LLM->>Srv: Stream .a2ui or JSONL chunk
    Srv->>Srv: Compile chunk + diff layout
    Srv-->>UI: Incremental UI + state updates (sandbox.a2ui.*)
    UI->>Srv: User taps Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: A2UI v1.0 client action envelope
```

*   **Sandboxed state isolation**: Surface data binds under
    `sandbox.a2ui.<surfaceId>`, which untrusted agent routes may write safely
    and which Aether purges automatically on navigation.
*   **Incremental native patching**: Only changed nodes and state values cross
    the wire, keeping animations, focus, and scroll position intact across
    **Android, iOS, Web, and Flutter**.

## Expose UI tools (`useTool`) and embed `<McpApp>`

Aether connects agentic UI in both directions—agents can render UI via A2UI, and
Aether screens can expose tools or host embedded MCP Apps:

*   **Offer screen actions to agents (`useTool`)**: Declare
    `useTool("apply_coupon", { description: "...", parameters: { ... }, execute:
    (args) => ... })` (or bind `form: "<form_id>"`) so browser and OS agents can
    invoke screen actions across **Android** (`AgentTools` and opt-in
    AppFunctions), **iOS** (`Intents` and App Intents), **Web** (WebMCP), and
    **Flutter** (`AgentToolBridge`). On untrusted routes, tools marked
    `consequential: true` require a linked `<form>` without `autoSubmit`
    (`AE1099`) so a human confirms the action.
*   **Embed MCP Apps (`<McpApp>`)**: Render interactive `ui://` MCP App
    resources inline with `<McpApp uri="ui://server/resource" input={{...}}
    onToolCall={(e) => ...} />` wrapped in `<Suspense>` and `<ErrorBoundary>`.
    Publishing `export const mcpApp = { uri: "ui://..." }` on an Aether route
    lets it render natively inside an isolated guest sandbox on **Android, iOS,
    Web, and Flutter**.

## Bundle static A2UI routes in `src/`

You can also place `.a2ui`, `.a2ui.json`, or `.a2ui.jsonl` files directly inside
`src/` alongside `.kt`, `.swift`, `.tsx`, `.dart`, and `.md` routes:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── dining/
        └── reserve.a2ui
```

Run `bin/aether dev` or `bin/aether build`—Aether detects and compiles every
A2UI route automatically, and every scaffolded project includes
`.agents/skills/aether_a2ui/SKILL.md` so coding agents know the exact A2UI
Express grammar out of the box.
