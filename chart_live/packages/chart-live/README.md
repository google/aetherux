# chart-live (npx CLI/MCP launcher)

> **CLI only:** `chart-live` has no browser/JS library entry point. For browser
> or bundler apps (Vite, esbuild, Rollup), install **`@aetherux/d3-live`** or
> **`mermaid-live`** instead.

Runs the `chart-live` command line and MCP server without installing Rust:

```bash
npx chart-live mcp                                   # MCP: mermaid_live_* and d3_* tools
npx chart-live d3 validate chart.d3.js -d rows.json  # lint and validate a D3 chart
npx chart-live mermaid render diagram.mmd -o out.svg
```

The launcher uses `$CHART_LIVE_BIN`, a local Cargo build of this workspace, or
downloads the release binary for your platform once into
`${XDG_CACHE_HOME:-~/.cache}/chart-live/v<version>/`.
