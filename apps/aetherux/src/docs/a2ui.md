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
title: "Stream live A2UI surfaces"
sidebar_title: "Stream live A2UI surfaces"
description: "Compile and stream A2UI Express (.a2ui) and A2UI v1.0 JSON and JSONL surfaces from an agent directly into native Android, iOS, Web, Flutter, and React Native apps."
tags: [a2ui, genui, streaming, agents, mcp, usetool]
layout: "default"
---

Stream model-generated A2UI responses directly into native Jetpack Compose,
SwiftUI, HTML, Flutter, and React Native views using `AetherHost`. Aether
compiles both standard A2UI v1.0 JSON and compact A2UI Express (`.a2ui`) on the
server and patches only changed nodes over the wire inside a sandbox.

![Same booking.a2ui.json restaurant reservation card rendered natively side by side across Android Jetpack Compose, iOS SwiftUI, and Web semantic HTML](/images/docs/native_embed_platforms.png)

## Before you begin

*   Embed `AetherHost` (or `<aether-host>` on the web) in your host app. See
    [Embed AI-generated UI](quickstart).
*   List your server endpoint under `sandbox.allowed_rpc` in
    `aether_app_config.json` (for example, `"/api/a2ui"`) so untrusted agent
    buttons can dispatch server actions safely.

## Choose an agentic UI format

Aether compiles three authoring formats to the same native wire protocol:

| Format | Token footprint | When to use |
| :--- | :--- | :--- |
| **A2UI Express (`.a2ui`)** | 51% fewer tokens and 77% fewer lines than A2UI JSON | Stream low-latency cards, forms, and modals from an LLM where output token cost and time-to-first-frame matter. Converts losslessly to and from A2UI v1.0 JSON. |
| **A2UI JSON and JSONL (`.a2ui.json`, `.a2ui.jsonl`)** | Standard A2UI v1.0 wire envelope | Interoperate directly with existing [A2UI v1.0](https://a2ui.org) agents, tool servers, and message buses. |
| **Compose, SwiftUI, JSX, or Flutter** | About 36% fewer tokens than styled UI | Author screens that need custom styling, list comprehensions, responsive breakpoints, 2D canvas drawing, or custom client state. |

## Reduce agent output tokens with A2UI Express

Standard A2UI JSON flattens every widget into an adjacency list of IDs, nested
wrapper objects, and explicit validation bindings. A2UI Express (`.a2ui`) keeps
the same reactive data model (`~data`) and component tree (`~view`) in a
compact, stream-friendly syntax.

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

Aether converts losslessly between `.a2ui` and A2UI v1.0 JSON, so you can
prompt your model in compact A2UI Express while exchanging standard A2UI v1.0
JSON on the wire.

## Stream incremental chunks into `AetherHost`

When a backend agent streams `.a2ui` or `.a2ui.jsonl` chunks over Server-Sent
Events (SSE) or WebSockets, Aether compiles each chunk incrementally and sends
only changed nodes and state deltas to the mounted `AetherHost`:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as Agent stream
    participant Srv as Aether streaming compiler
    participant UI as AetherHost
    LLM->>Srv: Stream .a2ui or JSONL chunk
    Srv->>Srv: Compile chunk + diff layout
    Srv-->>UI: Incremental UI + state updates (sandbox.a2ui.*)
    UI->>Srv: User taps Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: A2UI v1.0 client action envelope
```

On the server, feed incoming model chunks into
`aether_a2ui_compiler::session::Session` and serialize incremental
`LayoutResponse` (or `ActionResponse`) deltas back to connected clients:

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

Streaming surfaces enforce two runtime guarantees across all platforms:

*   **Sandboxed state isolation**: Surface data binds under
    `sandbox.a2ui.<surfaceId>`, which untrusted agent routes can write safely
    and which Aether purges automatically on navigation.
*   **Incremental native patching**: Only changed nodes and state values cross
    the wire, preserving animations, input focus, and scroll position on
    Android, iOS, Web, and Flutter.

## Expose screen tools and embed MCP Apps

Aether supports agentic interaction in both directions:

*   **Expose screen actions with `useTool`**: Declare
    `useTool("apply_coupon", { description, parameters, execute })` (or link
    `form: "<form_id>"`) so browser and OS agents can invoke screen actions
    across Android (`AgentTools` and opt-in AppFunctions), iOS (`Intents` and
    App Intents), Web (WebMCP), and Flutter (`AgentToolBridge`). On untrusted
    routes, tools marked `consequential: true` require a linked `<form>`
    without `autoSubmit` (`AE1099`) so a human confirms the action.
*   **Embed MCP Apps with `<McpApp>`**: Render interactive `ui://` MCP App
    resources inline inside `<Suspense>` and `<ErrorBoundary>` using
    `<McpApp uri="ui://server/resource" input={{...}} />` (with optional
    `onToolCall`). Exporting `export const mcpApp = { uri: "ui://..." }`
    publishes an Aether route as a sandboxed MCP App resource across Android,
    iOS, Web, and Flutter. See
    [Embed in Web](web#publish-a-screen-as-an-mcp-app) for the manifest format
    and guest bridge API.

## What's next

*   Explore the runnable Restaurant Finder A2UI demo in
    [`apps/aether_a2ui/README.md`](https://github.com/google/aetherux/blob/main/apps/aether_a2ui/README.md).
*   Embed `AetherHost` in [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter), or [React Native](react_native).
*   Bundle static `.a2ui` routes inside a standalone app in
    [Create and preview an app](multiplatform_apps).
