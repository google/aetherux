# `@aether/d3-live` (`<D3Live>`)

Renders standard D3 v7 data visualizations across Android, iOS, macOS, and Web:

1.  **Tier 1 (Ahead-of-Time Static SVG, 0 KB client JS):** Static
    `<D3Live code="..." data={[...]} />` and `<D3Live src="./chart.d3.js" />`
    charts without dynamic `.on(...)` mutations, zoom/drag/brush behaviors,
    transitions, or timers compile at build time directly into `NodeType::Svg`
    (`SvgElement` + `SvgHitRegion`s).
2.  **Tier 3 (Interactive Client Runtime):** Dynamic or interactive charts load
    the hybrid D3 v7.9.0 core (`d3-live-engine.min.js`, ~63 KiB gz) plus 7
    on-demand specialist chunks (`geo`, `chromatic`, `delaunay`, `hierarchy`,
    `force`, `behaviors`, `data`, each < 14 KiB gz) into Aether's single
    `boa_engine` via `script_modules` on Android and iOS (rendering `AE2D`
    display lists through `Ae2dCanvasPlayer`, accelerated by the Boa-free
    `d3-live` kernel extension for force (bit-exact `d3-force`), contours and
    Delaunay, with zero second JS engine linked)
    and inside a `sandbox="allow-scripts"` `connect-src 'none'` iframe on Web
    with nonce-authenticated on-demand chunk loading.

## Selection, Edges & Keyboard

| Prop / event | Behavior |
| --- | --- |
| `selectedMarks` | Controlled selection (array or comma-separated ids), drawn with rings. |
| `selectable` / `multiSelect` | Taps and Enter select; Shift/Cmd toggles. |
| `onSelect` | `{ids (JSON array), primaryId, source}` after every selection change. |
| `onEdgeClick` | Links with endpoints are `edge` hits; events carry `from` / `to`. |
| `panZoom` | Pinch/wheel/drag pan-zoom when the script has no `d3.zoom`. |
| `streaming` | Keeps the last good chart while code is still arriving. |
| `theme="css-vars"` | Always resolves colors from `--chart-*` tokens. |

All of this is generic manifest data (`client_only_props`, `hit_events`); the
compilers and runtimes have no D3-specific code.

## Capabilities & Untrusted Routes

`code` and `src` require the `scripts` capability (`capabilities.scripts`).
Untrusted routes are permitted (`security.untrusted.allow = ["scripts"]`) and
automatically isolated inside an unprivileged Boa realm on mobile and a
sandboxed `iframe` on Web.
