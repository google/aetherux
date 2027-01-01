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

# `@aetherux/d3-live`

Cross-platform D3 v7.9.0 chart engine (566/566 exports, 1,398/1,398 methods,
including full `d3-geo`) that evaluates standard `d3.*` scripts over a
deterministic virtual SVG document and emits retained 2D scenes (`D3Scene`),
standalone `<svg>` markup, and polygonal pick indices for web (`<d3-live>`),
Android (Compose), iOS (SwiftUI), CLI/MCP, and server-rendered charts.

Core bundles stay ~63 KiB gzipped; 7 specialist chunks (`geo`, `chromatic`,
`delaunay`, `hierarchy`, `force`, `behaviors`, `data`, each < 14 KiB gz) load
lazily on demand.

## Headless API

```js
import { compile, compileAsync, dispatch } from "@aetherux/d3-live";

// Synchronous `compile` works immediately for Core charts (bar, line, area, scatter, pie).
// Use `await compileAsync(...)` (or `await preloadChunks(code)`) when a script uses
// specialist chunks such as `d3.geoNaturalEarth1`, `d3.interpolateViridis`, or `d3.forceSimulation`.
const res = await compileAsync({
  code: `
    const x = d3.scaleBand().domain(data.map(d => d.month)).range([36, width - 8]).padding(0.2);
    const y = d3.scaleLinear().domain([0, d3.max(data, d => d.total)]).nice().range([height - 24, 8]);
    svg.append("g").attr("transform", \`translate(0,\${height - 24})\`).call(d3.axisBottom(x));
    svg.append("g").attr("transform", "translate(36,0)").call(d3.axisLeft(y));
    svg.selectAll("rect.bar").data(data).join("rect")
      .attr("class", "bar")
      .attr("x", d => x(d.month))
      .attr("y", d => y(d.total))
      .attr("width", x.bandwidth())
      .attr("height", d => y(0) - y(d.total))
      .attr("fill", "#2563eb")
      .on("click", (_ev, d) => emit("select", d.month));
  `,
  data: [{ month: "Jan", total: 42 }, { month: "Feb", total: 68 }],
  width: 360,
  height: 240,
  includeSvg: true,
});
```

## Custom Element

```js
import { defineD3LiveElement } from "@aetherux/d3-live/element";

defineD3LiveElement(); // registers <d3-live> once (also auto-registered on import)
const el = document.querySelector("d3-live");
el.data = [{ month: "Jan", total: 42 }, { month: "Feb", total: 68 }];
el.state = { selected: "Jan" };
el.code = `svg.selectAll("circle").data(data).join("circle")...`;
el.renderChart();

el.addEventListener("d3-render", (e) => console.log(e.detail.pickCount, e.detail.diagnostics));
el.addEventListener("d3-error", (e) => console.error(e.detail.diagnostics));
el.addEventListener("d3-emit", (e) => console.log(e.detail.name, e.detail.payload));
```

Or inline in HTML:

```html
<d3-live width="360" height="240">
  svg.append("circle").attr("cx", 180).attr("cy", 120).attr("r", 48).attr("fill", "steelblue");
</d3-live>
```
