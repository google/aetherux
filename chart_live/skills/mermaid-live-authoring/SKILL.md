---
name: mermaid-live-authoring
description: Writes Mermaid diagrams that Mermaid-Live renders natively (flowchart, sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta), within its limits, with node ids a host can react to, and fixes them from Mermaid-Live's ML diagnostics. Use when generating, streaming or repairing Mermaid for Mermaid-Live, `<mermaid-live>`, `MermaidLive` or Aether's `<MermaidLive>`. Don't use for other diagram types (gantt, mindmap, timeline), which Mermaid-Live does not draw.
---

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

# Authoring Mermaid for Mermaid-Live

## 1. Pick a supported family

Start the diagram with one of these headers; anything else is `ML102` (unknown)
or `ML301` (unsupported, not drawn):

-   `flowchart TD` / `flowchart LR` (or `graph`): processes, architectures,
    decisions.
-   `sequenceDiagram`: interactions over time.
-   `stateDiagram-v2`: state machines.
-   `classDiagram`: types and relationships.
-   `erDiagram`: data models.
-   `pie`: shares of a whole.
-   `xychart-beta`: bars and lines over categories.

Prefer `TD` for anything with more than five nodes in a row: diagrams wider than
4,096 units report `ML401` and are small on a phone.

## 2. Stay within the limits

Over any limit, nothing is drawn (`ML2xx`): 64 KiB of source, 2,000 statements,
500 nodes, 1,000 edges, 64 levels of nesting. Split large systems into several
diagrams.

## 3. Give things ids a host can use

Taps report the id you wrote, so choose short, stable, meaningful ids and put
the display text in the label:

```mermaid
flowchart LR
  client[Mobile app] -->|HTTPS| api{{API gateway}}
  api --> db[(Orders DB)]
  click api showApi "Open the API dashboard"
```

-   `click <id> <callback> "tooltip"` names a callback the host handles.
-   Never use `click ... href`: links are dropped (`ML302`).
-   Messages are reported as `message-1`, `message-2`, ... in order; slices by
    their label; bars and points as `{series}:{category}`.

## 4. Close what you open

Every `subgraph`, `loop` / `alt` / `opt` / `par` / `critical` / `break` / `rect`
ends with `end`; every `state X {`, `class X {` and ER entity `{` ends with `}`.
Unclosed blocks report `ML105`. Balance every `[`, `(`, `{` and `"` in a
statement (`ML104`).

## 5. Streaming

When a diagram is rendered while it is being generated, write it top-down and
line by line: Mermaid-Live holds back the unfinished last line and closes open
blocks, so each prefix draws. Declare nodes before styling them (`classDef`,
`class`, `style`).

## 6. Fix from diagnostics

Each diagnostic has a code, a line and often a `suggestedFix`; apply the fix and
render again until there are no errors or warnings:

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Code | Fix |
| :--- | :--- |
| `ML101` | Add a header and at least one statement |
| `ML102` | Use the suggested header (`flowchar` → `flowchart`) |
| `ML103` | Rewrite the statement in supported syntax (see the family's examples) |
| `ML104` | Balance brackets and quotes |
| `ML105` | Add the missing `end` or `}` |
| `ML2xx` | Split the diagram |
| `ML301` | Re-express it as a supported family |
| `ML302` | Replace `href` with a callback |
| `ML401` | Switch to `TD` or split |
| `ML402` | Shorten labels or add structure (subgraphs) |
<!-- mdformat on -->
