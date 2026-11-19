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

# `mermaid-live` CLI and MCP server

Validate, render, repair and share Mermaid diagrams from a shell, CI or an
agent, with no browser, Node or network.

```bash
cargo install mermaid-live-cli
```

## Commands

````bash
mermaid-live validate diagram.mmd             # diagnostics with line, column and fix
mermaid-live validate diagram.mmd --json      # the same as JSON (kind, counts, hits)
mermaid-live render diagram.mmd -o out.svg    # SVG (format from the extension)
mermaid-live render diagram.mmd -o out.png --theme dark --scale 2
mermaid-live render diagram.mmd --format ascii   # a terminal preview
mermaid-live render README.md -o diagrams/    # every ```mermaid block in a Markdown file
mermaid-live repair diagram.mmd -o fixed.mmd  # apply the fixes diagnostics make obvious
mermaid-live link diagram.mmd --qr            # a playground link (and QR code)
mermaid-live mcp                              # the MCP server on stdio
````

`-` (or no file) reads standard input. Formats: `svg`, `png`, `ascii`, `cl2d`
(the native canvas format), `ae2d` (Aether's display list) and `json` (the
report). Themes: `light`, `dark`, `css-vars`. Exit status: 0 when clean, 1 when
a diagram has errors, 2 for bad usage or I/O failures.

`repair` fixes header typos (`ML102`), unbalanced brackets (`ML104`), unclosed
blocks (`ML105`) and `click ... href` links (`ML302`) without a model, and
reports what remains.

`link` carries the diagram in the URL fragment (raw DEFLATE, base64url), so
nothing is uploaded; `--qr` prints a QR code a phone can scan when the link is
short enough.

PNG labels need a font: builds with the `embedded-font` feature carry one,
others use the system's fonts.

## MCP server

```bash
claude mcp add mermaid-live -- mermaid-live mcp
# or, without installing:
docker run -i --rm ghcr.io/google/mermaid-live
```

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Tool | Input | Output |
| :--- | :--- | :--- |
| `mermaid_live_validate` | `code`, `streaming` | Kind, node and edge counts, diagnostics |
| `mermaid_live_render` | `code`, `format` (`png`, `svg`, `ascii`), `theme`, `scale` | The image or text, plus hit targets and diagnostics |
| `mermaid_live_convert` | `code`, `path`, `format`, `theme`, `scale` | Writes `svg`, `png`, `cl2d`, `ae2d` or `json` to a file |
| `mermaid_live_link` | `code`, `qr`, `base` | Playground URL and QR text |
| `mermaid_live_repair` | `code` | Repaired source, edits, remaining diagnostics |
<!-- mdformat on -->

Prompts: `author_mermaid_diagram` (write, validate, render, fix until clean) and
`diagram_from_description` (pick a diagram type and draft it). The server's
instructions teach the validate → render → fix loop.
