# `mermaid-live-compiler` (`mermaid_live_compiler`)

A **zero-dependency, `#![forbid(unsafe_code)]`, pure-`std` Rust compiler** that
parses Mermaid diagram syntax and lowers it into standalone SVG strings, a typed
[`SvgDocument`](src/svg_primitives.rs) AST, or any custom 2D canvas via the
[`SvgSink`](src/svg_primitives.rs) streaming trait. It is the engine of
Mermaid-Live; most apps use the `mermaid-live` crate on top of it.

--------------------------------------------------------------------------------

## Why `mermaid-live-compiler`?

Most Rust documentation tools (`mdBook`, `Zola`, `rustdoc`, `pulldown-cmark`,
`comrak`) and native Rust GUI apps (`gpui`, `iced`, `egui`, `slint`, `dioxus`,
`tauri`) face a painful trade-off when rendering Mermaid diagrams:

-   **Client-side `mermaid.min.js`** pushes a ~2 MB JavaScript bundle to the
    browser, causes layout shift on page load, and cannot render in native apps,
    emails, PDFs, or offline environments.
-   **`mermaid-cli` (`mmdc`)** spawns a headless Chromium / Puppeteer instance
    taking **500 ms – 2,000 ms per diagram**.

`mermaid-live-compiler` compiles the **7 diagram families that make up 95%+ of
real-world engineering documentation** directly to clean vector SVG in **~20–80
microseconds** with **zero transitive crates** (`deps = []`):

Feature                          | `mermaid-live-compiler`    | `mermaid-cli` (`mmdc`)       | Client-side `mermaid.min.js`
:------------------------------- | :------------------------- | :--------------------------- | :---------------------------
**External dependencies**        | **0 (`std` only)**         | Node.js + Chromium (~300 MB) | ~2 MB browser JS bundle
**Compile latency / diagram**    | **~20–80 µs**              | ~500–2,000 ms                | Client-side DOM layout shift
**`#![forbid(unsafe_code)]`**    | **Yes**                    | N/A                          | N/A
**`wasm32-unknown-unknown`**     | **Yes (out of the box)**   | No                           | Browser-only
**Native 2D Canvas (`SvgSink`)** | **Yes (zero XML parsing)** | No                           | No

--------------------------------------------------------------------------------

## Supported Diagram Types (7 Families)

1.  **Flowcharts (`graph` / `flowchart`)**
    -   Directions: `TD`, `TB`, `LR`, `RL`, `BT`
    -   All **12 node shapes**:
        -   `A[Rectangle]`, `B(Rounded)`, `C([Stadium])`, `D[(Cylinder)]`,
            `E((Circle))`, `F(((DoubleCircle)))`
        -   `G[[Subroutine]]`, `H{{Hexagon}}`, `I>Asymmetric]`,
            `J[/Trapezoid\]`, `K[\TrapezoidAlt/]`, `L{Diamond}`
    -   Edges: directed (`-->`), dotted (`-.->`), thick (`==>`), open (`---`,
        `-.-`, `===`), bidirectional (`<-->`, `<-.->`, `<==>`), multi-target `&`
        chains (`A & B --> C & D`), pipe labels (`-->|label|`), and inline
        labels (`-- label -->`, `-. label .->`, `== label ==>`)
    -   Nested `subgraph ... end` bounding boxes and custom node styling
        (`classDef`, `class`, `:::className`, `style`)
2.  **Sequence Diagrams (`sequenceDiagram`)**
    -   `participant` / `actor` declarations (`as` aliases) and implicit
        participant discovery
    -   All **10 arrow types**: `->>`, `-->>`, `->`, `-->`, `-)`, `--)`, `-x`,
        `--x`, `<<->>`, `<<-->>`, and self-message loops
    -   `autonumber`, nested lifeline activations (`activate`/`deactivate` and
        `+`/`-` suffixes with stacked horizontal offsets)
    -   `Note left of`, `Note right of`, `Note over A,B`
    -   `loop`, `alt`/`else`, `opt`, `par`/`and`, `critical`, `break`, and
        shaded `rect` frames
3.  **State Diagrams (`stateDiagram` / `stateDiagram-v2`)**
    -   Distinct `[*]` start circle and terminal bullseye pseudostates
    -   Composite `state "Label" as Alias { ... }` blocks, `<<choice>>`
        diamonds, `<<fork>>`/`<<join>>` bars, and labeled transitions
4.  **Class Diagrams (`classDiagram`)**
    -   3-compartment UML class boxes (header + `<<interface>>` stereotypes,
        attributes compartment, and methods compartment separated by divider
        lines)
    -   Prefix and suffix UML relationships (`<|--`, `--|>`, `<|..`, `..|>`,
        `*--`, `--*`, `o--`, `--o`, `<--`, `-->`, `..>`, `<..`, `<-->`, `--`,
        `..`)
5.  **Entity-Relationship Diagrams (`erDiagram`)**
    -   Entity attribute tables (`type name PK/FK`)
    -   Identifying (`--`) and non-identifying (`..` and `.`) crow's-foot
        cardinality connectors (`||--o{`, `}|..|{`, `||.o{`, etc.)
6.  **Pie Charts (`pie`)**
    -   `pie title ...` and `pie showData` circular sector paths, full-circle
        single-slice handling, and percentage legend swatches
7.  **XY Charts (`xychart-beta` / `xychart`)**
    -   Vertical and `horizontal` Cartesian plots with `x-axis` categories or
        numeric ranges, `y-axis` auto-scaling or explicit `min --> max`,
        multi-series grouped `bar [...]` columns, and `line [...]` polylines
        with data markers

--------------------------------------------------------------------------------

## Quickstart

### 1. Render Mermaid to a Standalone `<svg>` String

```rust
use mermaid_live_compiler::{
    compile_mermaid_to_svg_string, compile_mermaid_to_svg_string_with_palette, MermaidPalette,
};

let diagram = r#"
flowchart LR
  subgraph Edge["Edge Layer"]
    A([Client App]) -->|HTTPS| B{{API Gateway}}
  end
  B ==>|gRPC| C[(Primary DB)]
  B -.->|Async| D((Audit Log))
"#;

// Built-in themes: "default" ("light"), "dark", or "css-vars" ("auto")
let (svg_light, width, height) = compile_mermaid_to_svg_string(diagram, "default");
let (svg_dark, _, _) = compile_mermaid_to_svg_string(diagram, "dark");

// Or build a custom brand palette at compile time:
const BRAND_PALETTE: MermaidPalette = MermaidPalette::LIGHT
    .with_accent("#7c3aed")
    .with_card_surface("#faf5ff", "#e9d5ff")
    .with_node_surface("#ffffff", "#c084fc", "#3b0764");

let (svg_brand, _, _) = compile_mermaid_to_svg_string_with_palette(diagram, &BRAND_PALETTE);
```

### 2. Responsive Light/Dark Mode via CSS Custom Properties (`"css-vars"`)

Passing `"css-vars"` (or `"auto"`) emits `var(--mermaid-*, <light-fallback>)`
fills and strokes so a single static `<svg>` automatically adapts to
`[data-theme="dark"]` or `@media (prefers-color-scheme: dark)` without
JavaScript:

```css
:root[data-theme="dark"] {
  --mermaid-card-bg: #0f172a;
  --mermaid-card-border: #334155;
  --mermaid-header-text: #60a5fa;
  --mermaid-subgraph-bg: #1e293b;
  --mermaid-subgraph-border: #3b82f6;
  --mermaid-subgraph-text: #93c5fd;
  --mermaid-node-bg: #1e293b;
  --mermaid-node-border: #475569;
  --mermaid-participant-border: #64748b;
  --mermaid-lifeline: #475569;
  --mermaid-node-text: #f8fafc;
  --mermaid-edge-stroke: #60a5fa;
  --mermaid-edge-label-text: #93c5fd;
  --mermaid-message-label-text: #cbd5e1;
}
```

--------------------------------------------------------------------------------

## Checked Compilation

[`compile`](src/compile.rs) and [`validate`](src/compile.rs) are the entry
points for diagrams from users or models:

-   **Limits** ([`Limits`](src/compile.rs)): input over 64 KiB, 2,000
    statements, 500 nodes, 1,000 edges or 64 levels of nesting is refused before
    layout (`ML2xx`), never drawn partially. [`check_limits`](src/compile.rs)
    checks without compiling.
-   **Streaming** (`CompileOptions::streaming`): a prefix of a diagram still
    arriving draws: its unfinished last line is held back and open blocks are
    closed (`ML106`).
-   **Hit targets** ([`SvgSink::record_hit_target`](src/svg_primitives.rs)): the
    bounds of every node, subgraph, participant, message, state, class, entity,
    slice, bar and point, keyed by the author's id, with `click` callbacks and
    tooltips.
-   **Diagnostics** ([`Diagnostic`](src/diagnostics.rs)): stable `ML` codes with
    severity, line, column and suggested fix; `aether_code()` maps them to
    Aether's `AE3002` / `AE3003`.

```rust
use mermaid_live_compiler::{codes, compile, CompileOptions, SvgDocument};

let mut doc = SvgDocument::new();
let report = compile(&mut doc, "flowchart TD\n  A --> B\n  ??? what\n", &CompileOptions::default());
assert!(report.drawn);
assert_eq!(report.diagnostics[0].code, codes::UNREAD_STATEMENT);
assert_eq!(report.diagnostics[0].line, 3);
```

## Integration Examples

### `pulldown-cmark` Markdown Filter (15 Lines)

Replace ```` ```mermaid```` code blocks with inline `<svg>` diagrams at build
time:

```rust
use mermaid_live_compiler::compile_mermaid_to_svg_string;
use pulldown_cmark::{CodeBlockKind, Event, html, Parser, Tag};

pub fn render_markdown_with_mermaid(md: &str, theme: &str) -> String {
    let mut in_mermaid = false;
    let mut mermaid_buf = String::new();
    let events = Parser::new(md).filter_map(|event| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang))) if lang.trim() == "mermaid" => {
            in_mermaid = true;
            mermaid_buf.clear();
            None
        }
        Event::Text(t) if in_mermaid => {
            mermaid_buf.push_str(&t);
            None
        }
        Event::End(Tag::CodeBlock(_)) if in_mermaid => {
            in_mermaid = false;
            let (svg, _, _) = compile_mermaid_to_svg_string(&mermaid_buf, theme);
            Some(Event::Html(svg.into()))
        }
        other => Some(other),
    });
    let mut html_out = String::new();
    html::push_html(&mut html_out, events);
    html_out
}
```

### Direct 2D Canvas / Arena Rendering via `SvgSink`

Native Rust UI frameworks (`gpui`, `iced`, `egui`, `slint`, or custom protocol
buffer arenas) can implement [`SvgSink`](src/svg_primitives.rs) to receive
geometric primitives directly with **zero intermediate allocations and zero XML
parsing**:

```rust
use mermaid_live_compiler::{compile_mermaid_into_sink, SvgSink};

struct MyCanvasSink;

impl SvgSink for MyCanvasSink {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        // Configure canvas viewport
    }
    fn push_rect(&mut self, id: &str, x: f64, y: f64, w: f64, h: f64, rx: f64, fill: &str, stroke: &str, sw: f64) {
        // Draw rounded rectangle directly onto GPU / 2D canvas
    }
    fn push_line(&mut self, id: &str, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &str, sw: f64, dash: Option<&str>) {
        // Draw line segment
    }
    fn push_circle(&mut self, id: &str, cx: f64, cy: f64, r: f64, fill: &str, stroke: Option<(&str, f64)>) {
        // Draw circle
    }
    fn push_path(&mut self, id: &str, d: &str, fill: &str, stroke: Option<(&str, f64)>, round_cap: bool, round_join: bool) {
        // Draw SVG path
    }
    fn push_text(&mut self, id: &str, x: f64, y: f64, text: &str, anchor: &str, fill: &str, size: &str, weight: &str, family: &str) {
        // Draw text label
    }
}
```

--------------------------------------------------------------------------------

## License

Licensed under the
[Apache-2.0 License](http://www.apache.org/licenses/LICENSE-2.0).
