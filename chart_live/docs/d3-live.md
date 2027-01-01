# D3-Live (`@aetherux/d3-live` & Aether `@aether/d3-live`)

> **Package name note:** Install **`@aetherux/d3-live`** from npm for standalone
> browser, Node, and Vite/bundler apps. The **`@aether/d3-live`** import
> specifier shown in the Aether JSX/TSX snippet below is Aether's internal
> compiler native-view identifier (not a published npm package).

D3-Live brings full, deterministic D3 v7.9.0 data visualizations (566/566
exports, 1,398/1,398 methods, including full `d3-geo`) across Web, Android,
iOS, macOS, and server-rendered Aether screens with **zero external runtime
dependencies**, **on-demand lazy chunking**, **native Rust kernel fast-paths
in Boa**, and **zero duplicate JavaScript engines**.

## Three-Tier Execution Model

| Tier             | When Selected      | Client JS Cost | Runtime             |
| ---------------- | ------------------ | -------------- | ------------------- |
| **Tier 1         | Static             | **0 KB**       | Compiles ahead of   |
: (Build-Time      : `code`/`src` and   :                : time into           :
: Static SVG)**    : static             :                : `NodeType\:\:Svg`   :
:                  : `data`/`state`     :                : (`SvgElement` +     :
:                  : without `.on(...)` :                : polygonal           :
:                  : mutations,         :                : `SvgHitRegion`s)    :
:                  : zoom/drag/brush    :                :                     :
:                  : behaviors,         :                :                     :
:                  : transitions, or    :                :                     :
:                  : timers             :                :                     :
| **Tier 2 (Server | Checked-in         | **0 KB**       | Warm pooled         |
: JIT, Trusted     : `.d3.js` routes    :                : `D3Engine` worker   :
: Only)**          : refreshed with     :                : emits `UIScreen` /  :
:                  : live server        :                : `ActionResponse`    :
:                  : datasets (server   :                : patches             :
:                  : `aot_route.rs`)    :                :                     :
| **Tier 3         | Dynamic            | **~63 KiB gz** | Runs inside         |
: (Interactive     : `data`/`state`     : core + 7 lazy  : Aether's single Boa :
: Client           : bindings,          : chunks         : runtime             :
: Runtime)**       : `.on(...)` DOM     : (< 14 KiB gz   : (`ScriptModules` +  :
:                  : mutations,         : each)          : `Ae2dCanvasPlayer`) :
:                  : `d3.zoom()`,       :                : on Android/iOS and  :
:                  : `d3.drag()`,       :                : sandboxed `iframe`  :
:                  : `d3.brush()`,      :                : / `<d3-live>` on    :
:                  : `d3.transition()`, :                : Web                 :
:                  : or `d3.timer()`    :                :                     :

## Hybrid Core, On-Demand Lazy Chunks & Native Rust Fast-Paths

D3-Live pairs its deterministic virtual SVG DOM, selection/join engine, virtual
clock/transitions, gesture-reporting behaviors, sandbox hardening, and seeded
RNG with upstream D3 v7.9.0 math/scale/shape/layout modules split into:

-   **Core (~63.3 KiB gz, ~375 ms cold load in Boa):** `d3-array`, `d3-color`,
    `d3-ease`, `d3-format`, `d3-interpolate`, `d3-path`, `d3-scale`,
    `d3-shape`, `d3-time`, `d3-time-format`, `d3-selection`, `d3-axis`,
    `d3-transition`/`d3-timer`, `d3-dispatch`, `schemeCategory10`,
    `schemeTableau10`, and `randomLcg`. Standard bar, line, area, scatter, and
    pie charts load **zero** specialist chunks.
-   **7 on-demand specialist chunks (< 14 KiB gz each):** `geo` (`d3-geo`),
    `chromatic` (`d3-scale-chromatic`), `delaunay` (`d3-delaunay` +
    `d3-contour`), `hierarchy` (`d3-hierarchy` + `d3-chord` + `d3-sankey`),
    `force` (`d3-force` + `d3-quadtree` + `d3-polygon`), `behaviors`
    (`d3-zoom` + `d3-drag` + `d3-brush`), and `data` (`d3-dsv` + `d3-random`).
-   **Automatic loading:** Hosts scan each script with `requiredChunks(code)`
    (any `d3.member` reference, plus every chunk when `d3` itself is aliased,
    passed, spread, or indexed) and load only the missing chunks before the
    script runs. In Boa (`D3Engine`, and Aether `ScriptModules` via
    `__aether_host__.loadChunks`) each chunk is evaluated as a top-level script
    with its own budget; on Web, `<d3-live>`, `<ae-d3-live>`, and
    `compileAsync(req)` fetch the chunks first (call
    `await preloadChunks(code)` before synchronous `compile()` when using
    specialist APIs directly). A member the scan cannot see (reached through a
    computed name) reports `DL305` instead of loading mid-script.
-   **Native Rust acceleration in Boa:** `simulation.tick(n)` with built-in
    forces, `contours`/`contourDensity` (`>= 16k` cell-thresholds), and
    `Delaunay`/`Voronoi` (`>= 256` points) run in native kernels the host binds
    as globals (`__d3_live_force__`, `__d3_live_contours__`,
    `__d3_live_delaunay__`; 20–250× faster than interpreted JS). The force
    kernel is a bit-exact port of `d3-force` and `d3-quadtree`: positions,
    velocities, `alpha` and the random state match D3 exactly. The standalone
    Rust engine binds the kernels itself; Aether apps get them from the
    Boa-free `d3-live` kernel extension (`crates/d3-kernels`, C ABI v1). On the
    web, for custom forces or a custom `randomSource`, D3 runs unaccelerated.
    `nativeKernels()` lists what is bound.

## Multi-Dialect Aether Usage

### JSX / TSX (inside Aether apps: `@aether/d3-live`; standalone npm: `@aetherux/d3-live`)

```tsx
import {useState} from 'react';
import {D3Live} from '@aether/d3-live';

const SALES = [
  {quarter: 'Q1', revenue: 42},
  {quarter: 'Q2', revenue: 68},
  {quarter: 'Q3', revenue: 91},
];

export default function RevenueScreen() {
  const [selected, setSelected] = useState('');
  return (
    <D3Live
      id="revenue_chart"
      data={SALES}
      width={480}
      height={280}
      code={`
        const x = d3.scaleBand().domain(data.map(d => d.quarter)).range([40, width - 20]).padding(0.25);
        const y = d3.scaleLinear().domain([0, d3.max(data, d => d.revenue)]).nice().range([height - 30, 20]);
        svg.append('g').attr('transform', 'translate(0,' + (height - 30) + ')').call(d3.axisBottom(x));
        svg.append('g').attr('transform', 'translate(40,0)').call(d3.axisLeft(y).ticks(5));
        svg.selectAll('rect.bar').data(data).join('rect')
          .attr('class', 'bar')
          .attr('id', d => 'bar-' + d.quarter)
          .attr('x', d => x(d.quarter))
          .attr('y', d => y(d.revenue))
          .attr('width', x.bandwidth())
          .attr('height', d => (height - 30) - y(d.revenue))
          .attr('fill', '#2563eb');
      `}
      onMarkClick={(e) => setSelected(e.id)}
    />
  );
}
```

### Kotlin Jetpack Compose

```kotlin
D3Live(
  id = "revenue_chart",
  src = "./charts/revenue.d3.js",
  width = 480,
  height = 280,
  onMarkClick = { e -> selected = e.id },
)
```

### SwiftUI (`onMarkTap`)

```swift
D3Live(
  id: "revenue_chart",
  src: "./charts/revenue.d3.js",
  width: 480,
  height: 280,
  onMarkTap: { e in selected = e.id }
)
```

### Flutter (`package:aether_flutter/d3_live.dart`, `onMarkTap`)

```dart
import 'package:aether_flutter/d3_live.dart';

D3Live(
  key: const ValueKey('revenue_chart'),
  src: './charts/revenue.d3.js',
  width: 480,
  height: 280,
  onMarkTap: (e) => setState(() => selected = e.id),
)
```

## Diagnostics

| Code    | Aether Code | Meaning                                             |
| ------- | ----------- | --------------------------------------------------- |
| `DL101` | `AE3002`    | JavaScript syntax error in chart script             |
| `DL102` | `AE3002`    | Runtime exception thrown while evaluating chart     |
:         :             : script                                              :
| `DL201` | `AE3002`    | Scene exceeded maximum virtual node budget          |
| `DL202` | `AE3002`    | Chart script exceeded maximum byte size             |
| `DL203` | `AE3002`    | Native 2D kernel work-unit budget exceeded          |
| `DL204` | `AE3002`    | Loop, recursion, stack, or wall-clock execution     |
:         :             : ceiling exceeded                                    :
| `DL301` | `AE3003`    | Network fetch (`d3.csv` / `d3.json` / `fetch`)      |
:         :             : blocked; pass `data` prop instead                   :
| `DL302` | `AE3003`    | Raw HTML markup (`selection.html()`) blocked on SVG |
:         :             : elements                                            :
| `DL303` | `AE3003`    | Disallowed tag (`<script>`, `<foreignObject>`,      |
:         :             : `<iframe>`) or `javascript\:` URL                   :
| `DL304` | `AE3003`    | Page DOM root (`d3.select('#chart')`, `d3.create`); `d3_repair` rewrites it to `svg` |
| `DL305` | `AE3003`    | A lazy chunk member was reached that the host did not load (synchronous `compile()` on web without `compileAsync()` / `preloadChunks()`, or a computed member name the chunk scan cannot see) |
| `DL401`–`DL407` | warning | Layout lint: clipping, overlapping labels, empty or degenerate marks, NaN, tiny text, no axes, unused `data` |
| `DL601`–`DL603` | warning | Accessibility lint: text contrast, unnamed targets, color-only series |

`validate` (CLI, MCP, `D3Engine::validate`) compiles the chart and then lints the
drawn scene (`crates/chart-scene/src/lint.rs`, shared with Mermaid-Live, plus
`crates/d3-live/src/lint.rs`). Lint findings are warnings; `ok` turns false only
for errors.

## Selection, edges, keyboard and events

Every mark with an `id`, a `<title>`, an `aria-label`, a listener, or bound data
with a key field (`id`, `key`, `name`, `label`, `category`, `month`) is a hit
target. Paths and lines bound to `{source, target}` (force links, sankey and tree
links, chord ribbons), or carrying `data-from` / `data-to`, are **edges** with
`from` and `to`; `data-pick-kind` overrides the kind. Marks win over edges, and
edges over groups, where they overlap. `from` / `to` travel through `CL2D`, Aether
`SvgHitRegion` (`from_id` / `to_id`) and every host's events.

| Feature | `<d3-live>` (web) | Compose `D3Live` | SwiftUI `D3Live` | Aether `<D3Live>` |
| :--- | :--- | :--- | :--- | :--- |
| Mark taps | `d3-mark-click` | `onMarkClick` | `onMarkTap` | `onMarkClick` |
| Edge taps (opt-in) | `edge-hits`, `d3-edge-click` | `onEdgeClick` | `onEdgeTap` | `onEdgeClick` / `onEdgeTap` |
| Hover | `d3-mark-hover`, `d3-edge-hover` (`null` on leave) | | | `onMarkHover` |
| Selection | `selectable`, `multi-select`, `selected-marks`, `setSelection()`, `d3-select` | `selectedIds`, `onSelectionChange` | `selection:` binding | `selectedMarks`, `onSelect` |
| Rings | outline-following focus and selection rings | selection rings | selection rings | focus and selection rings |
| Keyboard | arrows, Home/End, Enter/Space (Shift toggles), Escape, `0` | TalkBack actions | VoiceOver actions | same as web |
| Zoom / brush / drag | `d3-zoom`, `d3-brush` (1D and 2D), drag | gestures | gestures | `onZoom`, `onBrush` |
| Theme | `theme="auto"` follows `prefers-color-scheme` via `--chart-*` tokens | `D3Theme.AUTO` re-themes tokens | `.auto` | `theme` incl. `css-vars` |

Scripts get `theme = {mode, dark, bg, text, muted, grid, axis, accent, palette}`.
Under `auto` / `css-vars` the tokens are `var(--chart-<name>, <light value>)`, so
web pages switch light and dark with CSS alone and native canvases swap the token
colors without re-running the script.

## CLI and MCP

`d3-live` (standalone) and `chart-live d3` (unified with Mermaid-Live) share one
implementation; `chart-live mcp` serves the `d3_*` and `mermaid_live_*` tools on
one stdio server, and `npx chart-live mcp` runs it without Rust.

```bash
d3-live validate chart.d3.js -d rows.json            # errors + DL4xx/DL6xx lint
d3-live render   chart.d3.js -d rows.json -o out.png --reference mock.png --diff-out sheet.png
d3-live sim      chart.d3.js -d rows.json --actions '[{"type":"click","targetId":"bar-Q3"},{"type":"step","ms":300},{"type":"screenshot","label":"after"}]' -o strip.png
d3-live repair   browser-chart.js -o fixed.d3.js     # d3.csv / d3.select('#chart') / .html fixes
d3-live link     chart.d3.js -d rows.json --qr       # playground link with data and state
d3-live select   chart.d3.js -d rows.json --query "the top 3 bars"
d3-live edit     chart.d3.js -d rows.json --select Q3 --instruction "annotate this" --provider gemini --model gemini-flash-latest
d3-live from-image mock.png --visual-turns 2 -o chart.d3.js
```

MCP tools: `d3_validate`, `d3_render` (`reference` for comparison sheets),
`d3_convert`, `d3_sim`, `d3_repair`, `d3_select`, `d3_edit`, `d3_from_image`,
`d3_link`. All take `data` and `state`.

## AI: editing, talk-to-select, chart from image, voice

Bring your own model (Gemini, OpenAI-compatible, Anthropic, Ollama). One
implementation per concern, shared by every surface:

| | Rust core `chart-live-ai` | Web `d3-live/ai` (opt-in, ~12 KB gz) | Android / iOS |
| :--- | :--- | :--- | :--- |
| Selection-aware editing with validate, repair and constraints | `edit::edit` (CLI `edit`, MCP `d3_edit`) | `installChartAI(el).editChart()`, undo / redo, `dryRun` + `acceptEdit` | `D3AIEditor` (Kotlin, Swift) over `d3_live_ai_call` |
| Talk-to-select ("Q3 and Q4", "top 3 bars", "edges from API", "above 50", "leftmost") | `select::select` | `selectByText` (parity-tested against Rust) | `D3AIEditor.select` |
| Chart from image with visual refinement | `image::from_image` (CLI `from-image`, MCP `d3_from_image`) | `compileFromImage` | — |
| Voice ("Tap & Speak") | `voice::*` setup and tool mapping | `startVoice` (Gemini Live), `voiceFallback` (Web Speech) | `voice_setup` / `tool_action` ops |

Constraints (`preserveDataBinding`, `preserveAxes`, `noLintRegressions`,
`preservePicks`) are checked before an edit replaces the chart; a failing edit
never touches what is on screen. Aether apps link none of this: they use the web
plugin or their own host.
