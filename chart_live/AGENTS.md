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

# AGENTS.md — Chart-Live (Mermaid-Live & D3-Live) for coding agents

-   **Writing Mermaid diagrams for Mermaid-Live?** Read
    [`skills/mermaid-live-authoring/SKILL.md`](skills/mermaid-live-authoring/SKILL.md)
    or [`llms.txt`](llms.txt).
-   **Changing the code?** Keep the invariants below.

## Layout

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Path | What |
| :--- | :--- |
| `crates/mermaid-compiler/` | Parser, checks (`compile.rs`, `scan.rs`, `diagnostics.rs`), layout and per-family drawing; streams into `SvgSink` |
| `crates/chart-scene/` | `ChartScene` and its SVG, `CL2D` and `AE2D` writers, and the shared layout / accessibility lint (`lint.rs`); shared between Mermaid-Live and D3-Live |
| `crates/chart-accel/` | Zero-dependency Rust 2D geometry & layout kernels (Delaunay, marching-squares contours, force simulation, path hit-testing) |
| `crates/mermaid-live/` | The API every Mermaid host uses: `render`, `validate`, JSON |
| `crates/mermaid-ffi/` | C ABI (`include/mermaid_live.h`), `wasm32` exports, JNI (feature `jni`) |
| `crates/mermaid-cli/` | The `mermaid-live` CLI and MCP server |
| `crates/d3-live/` | Standalone Rust `D3Engine` hosting `d3-live` on `boa_engine` + `chart-accel` |
| `crates/d3-ffi/` | Standalone C ABI (`include/d3_live.h`) and JNI (feature `jni`) for non-Aether hosts |
| `crates/d3-cli/` | The `d3-live` CLI and MCP server (validate, render, sim, repair, select, edit, from-image, link) |
| `crates/chart-cli/` | `chart-live`: one CLI and MCP server routing to `mermaid-live` and `d3-live` |
| `crates/chart-share/` | Playground links and QR codes for both CLIs |
| `crates/chart-ai/` | Bring-your-own-model AI: editing, talk-to-select, chart from image, voice setup; no network of its own |
| `packages/mermaid-live/` | The npm package: `<mermaid-live>` and the headless API over the Wasm build |
| `packages/d3-live/` | Clean-room Apache-2.0 TypeScript D3 v7 engine, tree-shakeable ESM modules, `<d3-live>`, the engine-free interaction helpers, and the opt-in `d3-live/ai` bundle |
| `packages/chart-live/` | `npx chart-live` launcher |
| `mobile/` | Compose and SwiftUI `MermaidLive` and `D3Live`, the `CL2D` decoders, `MermaidAIEditor`, `D3AIEditor`, samples |
| `examples/`, `evals/` | Web gallery and playground; the model prompt set and scorer |
| `tests/firewall_test.py` | Checks the build graph never leaves `chart_live/` except for third-party code |
<!-- mdformat on -->

## Invariants

1.  **No host dependencies.** Nothing here depends on Aether or any app.
    `mermaid-compiler`, `chart-scene`, and `chart-accel` have zero external
    dependencies; `d3-live` uses `boa_engine` + `serde_json` for JS execution,
    and FFI/CLI crates use `jni` / `resvg` only. The firewall test enforces it.
2.  **Cargo alone builds and tests it.** Every directory under `crates/` is a
    workspace member, so a new crate needs no `Cargo.toml` edit; add its Bazel
    targets to `CHART_LIVE_TARGETS` and its `oss_sources` to the root `BUILD`.
3.  **One SVG, whichever path.** `ChartScene::to_svg` is byte-for-byte the
    compiler's `SvgDocument::to_svg_string`; `mermaid-live`'s tests check every
    family and theme. Change both writers together, or neither.
4.  **Refuse, never truncate.** Input over `Limits` draws nothing and reports
    `ML2xx`. Counting happens in `scan.rs` before layout and must never
    undercount what the compiler would draw.
5.  **Every streaming prefix draws.** With `streaming`, no prefix of a valid
    diagram reports an error
    (`every_streaming_prefix_of_the_corpus_draws_without_errors`).
6.  **Hit ids are the author's ids.** A hit target's `id` is what the author
    wrote (`Client`), never a generated SVG id; ids Mermaid lacks follow the
    documented scheme (`message-N`, slice label, `{series}:{category}`).
7.  **Diagnostic codes are stable.** Never renumber an `ML` code; add new ones.
    `Diagnostic::aether_code` maps syntax and limit errors to `AE3002` and
    unsupported types to `AE3003`.
8.  **The FFI never panics across the boundary.** Every `extern` function
    catches unwinds; the native release profile keeps `panic = "unwind"`.
    `wasm32` cannot unwind, so the `wasm` profile aborts and the JS layer
    discards a trapped instance.
9.  **Inert output.** No scripts, no network, no links; `click ... href` is
    dropped with `ML302`.
10. **One decoder per platform, one format.** The Kotlin and Swift `CL2D`
    decoders follow `chart-scene/src/cl2d.rs`; a format change bumps
    `CL2D_VERSION` and updates all three.
11. **AI is opt-in and never in the core.** `chart-ai` makes no network calls
    except through a caller's `Transport`; it links only into the CLIs and
    `d3-ffi`. The web `d3-live/ai` bundle adds nothing to the engine or element
    bundles, and its talk-to-select matches the Rust core on
    `crates/chart-ai/testdata/select_cases.json` (`d3_live_ai_parity_test`).

## Commands

```bash
cargo test --all-features                       # every crate
cargo clippy --all-targets --all-features       # lint
cargo build --target wasm32-unknown-unknown --profile wasm -p mermaid-live-ffi
(cd packages/mermaid-live && npm install && npm test)
```
