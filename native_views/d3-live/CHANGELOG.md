# Changelog — `@aether/d3-live`

## Unreleased

-   Native kernels on Android and iOS come from the Boa-free `d3-live` kernel
    extension (`libd3_live_kernels_shared.so`, `D3LiveKernelsC`) instead of
    Aether's core: bit-exact `d3-force` ticks, contours and Delaunay.
-   Selection: `selectedMarks`, `selectable`, `multiSelect` props and an
    `onSelect {ids, primaryId, source}` event, drawn with selection rings on
    every platform.
-   Edges: links with endpoints become `edge` hit regions; `onEdgeClick`
    (`onEdgeTap` in SwiftUI/Flutter) and `from`/`to` fields on mark events.
-   Keyboard focus ring and arrow/Home/End/Enter navigation on Web, plus
    platform accessibility semantics on Android and iOS.
-   `panZoom` (view pan/zoom without `d3.zoom`), 2D brush, `streaming` (keep
    the last good chart while code arrives) and `theme="css-vars"`.

## 1.0.0

-   Initial release of `@aether/d3-live` (`<D3Live>`) on native view contract
    `^3`.
-   Tier-1 build-time static lowering to `NodeType::Svg` (`SvgElement` +
    `SvgHitRegion`s, 0 KB client JS) for static charts.
-   Tier-3 client execution inside Aether's single Boa runtime
    (`ScriptModules` + `Ae2dCanvasPlayer`) on Android & iOS with zero extra JS
    engine or native compiler binary, and custom element / sandboxed `iframe`
    execution on Web.
