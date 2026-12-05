---
name: d3-live-authoring
description: Writes D3 v7 chart scripts that D3-Live runs natively and identically on web, Android, iOS, CLI and MCP (no browser DOM, no network), with stable mark and edge ids a host can select, accessible names, and clean DL lint; tests interactions with d3_sim and fixes charts from DL diagnostics. Use when generating, editing, streaming or repairing D3 code for D3-Live, `<d3-live>`, `D3Live` (Compose/SwiftUI), Aether's `<D3Live>`, or the `d3-live` / `chart-live` CLI and MCP tools. Don't use for Mermaid diagrams (use mermaid-live-authoring) or for browser-only D3 that manipulates page DOM.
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

# Authoring D3 charts for D3-Live

## 1. The script contract

A D3-Live chart is the *body* of a function. It is called as:

```js
(d3, svg, data, state, width, height, theme, emit) => { /* your code */ }
```

| Binding | What it is |
| :--- | :--- |
| `d3` | Full D3 v7.9.0 API (all scales, shapes, curves, axes, full `d3-geo` projections/streams/clipping, full `d3-scale-chromatic`, hierarchy, force, sankey, chord, delaunay/voronoi, contours, zoom, brush, drag, transitions, timers, dsv, random, formats). Specialist modules load lazily and transparently. |
| `svg` | The root `<svg>` selection, already sized `width` × `height` with a `viewBox`. Draw into it. |
| `data` | The host's dataset (parsed JSON). Never fetch. |
| `state` | Host state (selection, filters, toggles). Read it to render variants. |
| `width`, `height` | Chart size in units. |
| `theme` | `{mode, dark, bg, text, muted, grid, axis, accent, palette[10]}`. Use these for colors so light, dark and `css-vars` hosts all look right. |
| `emit(name, payload)` | Sends an event to the host (`onEmit` / `d3-emit`). |

Never:

- `d3.csv` / `d3.json` / `fetch` (`DL301`): read `data`.
- `d3.select("body")`, `d3.select("#chart")`, `d3.create("svg")`, `document.*` (`DL304`): draw into `svg`.
- `.html(...)` on SVG (`DL302`), `<foreignObject>`, `<script>`, `<iframe>`, `javascript:` links (`DL303`).
- `return svg.node()`: nothing to return.

`d3-live repair` / `d3_repair` rewrites all of these automatically.

## 2. Make every mark addressable

Hosts select, announce, focus and edit marks by **id**. A mark becomes a hit
target when it has an `id`, a `<title>`, an `aria-label`, an event listener, or
bound data with a key field (`id`, `key`, `name`, `label`, `category`, `month`).

```js
svg.selectAll("rect").data(data, d => d.month).join("rect")
  .attr("id", d => `bar-${d.month}`)                 // stable id
  .attr("aria-label", d => `${d.month}: ${d.total}`) // spoken name
  .on("click", (event, d) => emit("select", d.month));
```

Links are **edges**. A path or line bound to `{source, target}` (force links,
sankey links, tree links, chord ribbons) is an edge with `from` / `to`
automatically; set `data-from` / `data-to` (and `data-pick-kind="edge"`) for
anything else. Hosts report taps as `onEdgeClick` / `d3-edge-click` with the
endpoints, and AI selection understands "edges from API".

## 3. Use the theme

```js
const color = d3.scaleOrdinal(theme.palette);
svg.append("g").call(d3.axisLeft(y)).attr("color", theme.axis);
svg.selectAll("text.label").attr("fill", theme.text);
```

Hard-coded `#000` text on a dark host fails `DL601` (contrast).

## 4. Interaction

- `.on("click" | "pointermove" | "pointerenter" | "pointerleave", (event, d) => ...)`:
  hit testing is exact (polygons, arc slices, stroked lines).
- `d3.zoom()`, `d3.brushX()` / `d3.brushY()` / `d3.brush()`, `d3.drag()`: the
  host translates pinch, wheel, drag and pan into these.
- `selection.transition().duration(ms)`, `d3.timer`, `d3.interval`: the host
  drives frames; static charts need no client runtime.
- Tooltips: append a `div` to `d3.select("body")` *only* for tooltips (it
  becomes a native overlay), or use `<title>` children.

## 5. Layout rules the linter checks

| Code | Rule |
| :--- | :--- |
| `DL401` | Keep marks and labels inside `[0, width] × [0, height]`: use margins. |
| `DL402` | No overlapping labels: fewer ticks (`.ticks(5)`), rotate long ticks, shorten. |
| `DL403` | Draw something visible with a positive size. |
| `DL404` | No `NaN` / `Infinity`: coerce strings (`+d.value`), guard `undefined`. |
| `DL405` | Labels ≥ 8 px (prefer 10–12 px). |
| `DL406` | Three or more data marks need axes, labels or a legend. |
| `DL407` | Bind the `data` you were given (`.data(data)`), don't hard-code values. |
| `DL601` | Text contrast ≥ 4.5:1 (3:1 for large text). |
| `DL602` | Interactive marks need names (key field, `aria-label` or `<title>`). |
| `DL603` | Several series colors need a legend or direct labels. |

## 6. Verify loop (MCP or CLI)

1. `d3_validate` (`d3-live validate --json`): fix every error **and** warning.
2. `d3_render` (`format: "png"`): look at it. With a target image, pass
   `reference` and read `foregroundIou` / `edgeIou`.
3. `d3_sim`: click by `targetId`, hover, zoom, brush, drag, `step` time; check
   `emitted`, `tooltip`, `zoomTransform`, `brushSelection`.
4. `d3_link`: share a playground link (with data and state) when done.

`chart-live mcp` serves these tools together with the Mermaid ones.

## 7. Example

```js
const m = {top: 16, right: 16, bottom: 32, left: 40};
const x = d3.scaleBand().domain(data.map(d => d.month)).range([m.left, width - m.right]).padding(0.2);
const y = d3.scaleLinear().domain([0, d3.max(data, d => d.total)]).nice().range([height - m.bottom, m.top]);
svg.append("g").attr("transform", `translate(0,${height - m.bottom})`).call(d3.axisBottom(x)).attr("color", theme.axis);
svg.append("g").attr("transform", `translate(${m.left},0)`).call(d3.axisLeft(y).ticks(5)).attr("color", theme.axis);
svg.selectAll("rect").data(data, d => d.month).join("rect")
  .attr("id", d => `bar-${d.month}`)
  .attr("aria-label", d => `${d.month}: ${d.total}`)
  .attr("x", d => x(d.month)).attr("y", d => y(d.total))
  .attr("width", x.bandwidth()).attr("height", d => y(0) - y(d.total))
  .attr("fill", d => d.month === state.selected ? theme.palette[1] : theme.accent)
  .on("click", (e, d) => emit("select", d.month));
```
