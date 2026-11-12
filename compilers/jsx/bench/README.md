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

# JSX Compiler Benchmark (`aether_compiler_bench`)

This benchmark measures end-to-end compilation of the reference application's 17
tutorial routes (`apps/aetherux/src/jsx/NN_*.tsx`) into canonical `UIScreen`
protobuf wire bytes, alongside a baseline measuring TypeScript's single-file
`ts.transpileModule` on the same `.tsx` files.

## What Is Measured

| Mode | Runner | What is included |
| --- | --- | --- |
| **Aether, warm** | [`aether_compiler_bench`](src/main.rs) | Full `compile()` calls in a single process over 200 timed rounds (after 20 untimed warmup rounds), interleaving all 17 routes per round. Includes pre-scan, `oxc` parse, AST depth checks, `oxc_semantic` name resolution, module graph linking (with `PARSED_MODULE_CACHE` hits on shared imports), hook/JSX/CEL/command/script lowering, 1-pass deterministic `upb_Encode` serialization, and persistent worker-thread dispatch + arena teardown. Source files and imports are preloaded into a `MemoryFileResolver` before timing begins. |
| **Aether, cold** | `aether_compiler_cli` (median of 10 process launches per route) | **Process:** OS process launch, dependency preloading from disk, compilation, and writing the `.pb` output file.<br>**Compile:** The `Compile latency` figure printed by the CLI for that single cold `compile()` call (including first-touch page faults, cold `PARSED_MODULE_CACHE`, and spawning the initial 64 MiB compile worker thread). |
| **`transpileModule`, warm** | [`transpile_bench.cjs`](transpile_bench.cjs) | TypeScript's `ts.transpileModule` in a single Node process over the same 200 interleaved rounds (`jsx: react-jsx`, `target: ES2020`, `module: ESNext`, `isolatedModules: true`). Performs single-file syntax stripping and JSX-to-JS emission only (no type checking, no import resolution, no bundling). |
| **`node` + TS, cold** | `node transpile_bench.cjs --once` (median of 10 process launches per route) | **Process:** Node startup, loading `typescript.js`, and transpiling the single route file.<br>**Transpile:** The single `ts.transpileModule` call inside the fresh Node process before V8 JIT warmup. |

> [!NOTE]
> The two pipelines perform different work: `ts.transpileModule` is a lower
> bound for what a JS toolchain spends rewriting syntax on a single file before
> bundling or module resolution, whereas the Aether columns measure the complete
> multi-module compilation to canonical `UIScreen` wire bytes.

## Running the Benchmark

Always build with `-c opt` (`run.py` rejects `fastbuild` and `dbg` binaries
unless `--allow-unoptimized` is passed for local debugging):

```bash
bazel build -c opt \
    //compilers/jsx/bench:aether_compiler_bench \
    //compilers/jsx:aether_compiler_cli

python3 compilers/jsx/bench/run.py \
    --phases --markdown-out /tmp/bench.md --json-out /tmp/bench.json
```

Useful flags for `run.py`:

* `--phases`: Collects per-phase timings via `compile_with_timings` (`parse`,
  `limits`, `semantic`, `modules`, `lower`, `script`, `finish`, `serialize`,
  `thread`).
* `--skip-node`: Skips the Node/TypeScript baseline when iterating on Rust
  compiler performance.
* `--filter <substring>`: Restricts the run to matching routes (e.g.,
  `--filter 09_`).

### Heap Allocation Counting & Attribution

In addition to wall-clock timings, `aether_compiler_bench` wraps the system
allocator with a `CountingAllocator` (`GlobalAlloc`) and records the exact count
and total bytes of Rust heap allocations (`Vec`, `String`, `Box`, `oxc` AST
arena chunks) made during a single compile of each route after warmup. (Note
that `upb` protobuf arenas allocate directly via C `malloc`/`free` outside
Rust's `GlobalAlloc`.)

Because allocation counts are deterministic across runs and machines, they show
allocation reductions even when wall-clock changes are within noise. To
attribute allocations to source functions and line numbers:

```bash
bazel-bin/compilers/jsx/bench/aether_compiler_bench \
    --src apps/aetherux/src \
    --warmup 1 --alloc-sites > /tmp/stacks.txt

python3 compilers/jsx/bench/alloc_sites.py \
    /tmp/stacks.txt --by-fn --depth 1 --top 50
```

## Results

Measured 2026-09-25 on AMD EPYC 7B13 (64 cores, Linux 7.1.6-1rodete1-amd64);
Rust binaries from `k8-opt`; Node v24.11.1, TypeScript 5.9.0-dev; warm = 200
rounds after 20 untimed, cold = median of 10 process launches.

| Route                        | Source   | Aether warm median | p95     | `transpileModule` warm median | p95      | TS ÷ Aether | Aether cold (process / compile) | `node` + TS cold (process / transpile) |
| ---------------------------- | -------- | ------------------ | ------- | ----------------------------- | -------- | ----------- | ------------------------------- | -------------------------------------- |
| 00_overview_hub              | 13.3 KB  | 0.51 ms            | 0.59 ms | 4.19 ms                       | 5.05 ms  | 8.3×        | 11.27 / 1.22 ms                 | 332.17 / 75.81 ms                      |
| 01_layout_fundamentals       | 6.3 KB   | 0.31 ms            | 0.38 ms | 1.90 ms                       | 2.11 ms  | 6.2×        | 12.30 / 1.47 ms                 | 290.01 / 60.06 ms                      |
| 02_interactive_states        | 9.0 KB   | 0.48 ms            | 0.57 ms | 3.06 ms                       | 4.35 ms  | 6.3×        | 12.29 / 1.39 ms                 | 306.26 / 72.54 ms                      |
| 03_design_tokens_theming     | 12.4 KB  | 0.47 ms            | 0.55 ms | 3.47 ms                       | 3.85 ms  | 7.4×        | 11.88 / 1.23 ms                 | 305.34 / 70.02 ms                      |
| 04_navigation_routing        | 7.2 KB   | 0.35 ms            | 0.41 ms | 2.19 ms                       | 2.48 ms  | 6.2×        | 11.36 / 1.08 ms                 | 294.31 / 63.31 ms                      |
| 05_scroll_repeating_feeds    | 9.8 KB   | 0.42 ms            | 0.50 ms | 2.87 ms                       | 3.31 ms  | 6.8×        | 12.21 / 1.14 ms                 | 310.05 / 71.77 ms                      |
| 06_gestures_animations       | 10.3 KB  | 0.49 ms            | 0.57 ms | 3.14 ms                       | 3.48 ms  | 6.4×        | 11.66 / 1.18 ms                 | 308.62 / 74.97 ms                      |
| 07_vector_canvas             | 9.3 KB   | 0.61 ms            | 0.79 ms | 3.10 ms                       | 3.96 ms  | 5.1×        | 11.72 / 1.40 ms                 | 309.25 / 73.97 ms                      |
| 08_rich_third_party_views    | 11.5 KB  | 0.59 ms            | 0.88 ms | 3.27 ms                       | 3.68 ms  | 5.5×        | 11.45 / 1.22 ms                 | 304.14 / 71.48 ms                      |
| 09_todomvc                   | 9.8 KB   | 0.66 ms            | 0.89 ms | 3.82 ms                       | 4.40 ms  | 5.8×        | 12.24 / 1.51 ms                 | 315.53 / 80.90 ms                      |
| 10_device_integrations       | 13.9 KB  | 0.67 ms            | 0.79 ms | 4.79 ms                       | 13.80 ms | 7.2×        | 12.06 / 1.56 ms                 | 323.16 / 88.29 ms                      |
| 11_inpage_navigation         | 8.1 KB   | 0.33 ms            | 0.38 ms | 1.91 ms                       | 2.21 ms  | 5.8×        | 11.43 / 0.94 ms                 | 296.69 / 61.40 ms                      |
| 12_streaming_ssr             | 4.4 KB   | 0.25 ms            | 0.29 ms | 1.40 ms                       | 1.90 ms  | 5.6×        | 10.94 / 0.83 ms                 | 288.37 / 57.00 ms                      |
| 13_component_gallery         | 17.3 KB  | 0.76 ms            | 0.88 ms | 5.74 ms                       | 14.21 ms | 7.5×        | 12.10 / 1.68 ms                 | 320.87 / 85.36 ms                      |
| 14_offline                   | 7.0 KB   | 0.36 ms            | 0.43 ms | 2.23 ms                       | 2.57 ms  | 6.1×        | 11.75 / 1.06 ms                 | 320.17 / 69.19 ms                      |
| 15_async_resources           | 9.7 KB   | 0.43 ms            | 0.49 ms | 2.84 ms                       | 3.29 ms  | 6.6×        | 11.62 / 1.10 ms                 | 330.61 / 75.90 ms                      |
| 16_entities                  | 17.9 KB  | 0.70 ms            | 0.80 ms | 4.98 ms                       | 13.68 ms | 7.1×        | 11.68 / 1.40 ms                 | 352.19 / 90.69 ms                      |
| **all 17 routes, one round** | 177.1 KB | **8.49 ms**        | 9.59 ms | **63.31 ms**                  | 70.38 ms | **7.5×**    | 199.96 / 21.41 ms               | 5307.74 / 1242.67 ms                   |

### Phase Breakdown and Allocations (`--phases`)

Phase medians in µs (each row is one route's compile; the phases of one sample
sum to its whole-call time up to clock granularity); allocations = Rust heap
allocations of one compile (count, KB requested), exact:

| Route                        | whole call | parse | limits | semantic | modules | lower | script | finish | serialize | thread | allocs | alloc KB |
| ---------------------------- | ---------- | ----- | ------ | -------- | ------- | ----- | ------ | ------ | --------- | ------ | ------ | -------- |
| 00_overview_hub              | 507        | 115   | 5      | 42       | 6       | 218   | 0      | 3      | 49        | 58     | 456    | 228      |
| 01_layout_fundamentals       | 306        | 59    | 2      | 24       | 15      | 123   | 0      | 2      | 28        | 47     | 262    | 139      |
| 02_interactive_states        | 485        | 94    | 5      | 46       | 19      | 207   | 9      | 5      | 40        | 53     | 445    | 238      |
| 03_design_tokens_theming     | 472        | 105   | 4      | 40       | 17      | 186   | 6      | 4      | 46        | 54     | 288    | 227      |
| 04_navigation_routing        | 352        | 70    | 3      | 30       | 16      | 140   | 0      | 3      | 33        | 49     | 271    | 142      |
| 05_scroll_repeating_feeds    | 425        | 90    | 4      | 42       | 17      | 160   | 6      | 6      | 37        | 53     | 372    | 167      |
| 06_gestures_animations       | 492        | 104   | 6      | 46       | 19      | 193   | 18     | 4      | 39        | 54     | 394    | 242      |
| 07_vector_canvas             | 608        | 96    | 5      | 41       | 18      | 325   | 7      | 4      | 42        | 55     | 379    | 234      |
| 08_rich_third_party_views    | 590        | 101   | 4      | 37       | 31      | 308   | 0      | 4      | 41        | 51     | 357    | 223      |
| 09_todomvc                   | 656        | 125   | 8      | 64       | 44      | 239   | 50     | 5      | 49        | 58     | 615    | 297      |
| 10_device_integrations       | 670        | 139   | 7      | 62       | 44      | 270   | 13     | 6      | 57        | 59     | 590    | 266      |
| 11_inpage_navigation         | 329        | 73    | 2      | 26       | 15      | 126   | 0      | 2      | 27        | 50     | 240    | 143      |
| 12_streaming_ssr             | 251        | 46    | 2      | 21       | 13      | 92    | 0      | 1      | 22        | 46     | 190    | 129      |
| 13_component_gallery         | 764        | 162   | 8      | 70       | 20      | 321   | 12     | 10     | 83        | 64     | 557    | 389      |
| 14_offline                   | 365        | 76    | 4      | 39       | 18      | 119   | 17     | 5      | 27        | 50     | 333    | 162      |
| 15_async_resources           | 431        | 90    | 5      | 39       | 18      | 170   | 6      | 4      | 38        | 52     | 328    | 161      |
| 16_entities                  | 703        | 161   | 8      | 63       | 24      | 311   | 5      | 5      | 53        | 61     | 511    | 406      |
| **all 17 routes, one round** | **8495**   | 1750  | 91     | 760      | 368     | 3583  | 159    | 83     | 733       | 962    | 6588   | 3793     |

### Protobuf Kernel, 1-Pass Canonical Encoding, and Arena Discipline

The Bazel build configures the `upb` Rust protobuf kernel with fasttable
decoding enabled across the project. Comparing the `upb` optimizations against
the `C++` protobuf kernel on the same machine (`run.py --skip-node --phases`):

| Configuration                                                   | all 17 routes, warm median | p95         | `serialize` phase | `lower` phase | `thread` phase | cold, all 17 (process / compile) | per-route warm range |
| --------------------------------------------------------------- | -------------------------- | ----------- | ----------------- | ------------- | -------------- | -------------------------------- | -------------------- |
| **`upb` + 1-pass `upb_Encode` + in-place `*_mut()` (current)**  | **8.49 ms**                | **9.59 ms** | **733 µs**        | **3,583 µs**  | **962 µs**     | **199.96 / 21.41 ms**            | **0.25–0.76 ms**     |
| `upb` + 1-pass `upb_Encode` (before in-place `*_mut()`)         | 9.21 ms                    | 9.91 ms     | 759 µs            | 3,840 µs      | 1,452 µs       | 199.21 / 21.56 ms                | 0.27–0.85 ms         |
| `upb` + `fasttable` (3-pass serialize→decode→encode)            | 11.18 ms                   | 11.79 ms    | 2,298 µs          | 3,859 µs      | 1,751 µs       | 200.73 / 22.82 ms                | 0.31–1.04 ms         |
| `upb` (`fasttable=false`, 3-pass)                               | 11.45 ms                   | 11.96 ms    | 2,612 µs          | 3,827 µs      | 1,738 µs       | 201.45 / 23.00 ms                | 0.32–1.09 ms         |
| `C++` kernel (3-pass via `aether_wire_canonicalize_ui_screen`)  | 10.05 ms                   | 10.93 ms    | 1,590 µs          | 4,008 µs      | 1,196 µs       | 239.25 / 44.49 ms                | 0.29–0.91 ms         |

* **1-pass canonical encoding (`aether_wire_encode_canonical_msg`):** Under the
  `upb` kernel, `UIScreen::serialize_canonical()` (`aether_wire`) passes the
  live in-memory `upb_Message` pointer directly to `upb_Encode` with
  `kUpb_EncodeOption_Deterministic | kUpb_EncodeOption_CheckRequired` on a
  64 KiB stack-seeded scratch arena. This eliminates the intermediate
  `Message::serialize()` and `upb_Decode()` passes (which remain only for
  `#[cfg(cpp_kernel)]` and raw-bytes FFI callers), reducing the `serialize`
  phase across all 17 routes by **68.1%** (`2,298 µs → 733 µs`) and removing 17
  intermediate `Vec<u8>` buffer allocations (`3,948 KB → 3,793 KB`).
* **In-place singular-submessage mutation (`*_mut()`):** In the Rust `upb`
  bindings, constructing a submessage via `Foo::new()` allocates a separate
  `upb_Arena` and `parent.set_child(owned)` fuses the two arenas via
  `upb_Arena_Fuse`. Mutating singular submessages in place through
  `parent.child_mut()` allocates directly inside the parent message's existing
  arena block with zero child-arena creation or fusing. Applying this across
  `aether_style_kv` (`DimensionValue`, `ColorValue`, `BorderSide`,
  `TransformInfo`, `GradientInfo`) and `aether_compiler` (CEL `Expr` variants,
  command `*_params`, `AnimationSpec`, SVG `PaintValue`) eliminates ~3,500
  transient child arenas per 17-route round, cutting `lower` (`3,840 µs →
  3,583 µs`) and `thread` teardown by **33.7%** (`1,452 µs → 962 µs`).
* **`upb` vs `C++`:** With 1-pass `upb_Encode` and in-place submessage mutation,
  `upb` outperforms the `C++` kernel on both **warm** (`8.49 ms` vs `10.05 ms`)
  and **cold** (`21.41 ms` vs `44.49 ms`, where C++ pays one-time
  `DescriptorPool` table initialization on first touch) compiles while producing
  byte-identical wire output.

## Interpreting the Results

* **Warm (development server / bundler):** A single route compiles to canonical
  wire bytes in **0.25–0.76 ms** (**8.49 ms** for all 17 routes). TypeScript's
  `ts.transpileModule` takes **1.40–5.74 ms** per route (**63.31 ms** for all
  17), making Aether **5.1–8.3× faster** per route (**7.5× overall**). The
  higher `transpileModule` p95 on larger files (`13–14 ms` vs `4–6 ms` median)
  reflects V8 garbage-collection pauses.
* **Cold (one-shot CLI):** A cold `aether_compiler_cli` invocation takes
  **11–12 ms** end to end, of which **0.83–1.68 ms** is spent inside `compile()`
  and the remainder is OS process startup and reading source files. A cold
  `node` + `typescript.js` process takes **288–352 ms** (**57–91 ms** for the
  unwarmed `transpileModule` call).
* **Why cold `compile()` (`0.83–1.68 ms`) exceeds warm median (`0.25–0.76 ms`):**
  The cold CLI measurement is the process's very first compile, so it includes
  spawning the first 64 MiB worker thread in `COMPILE_WORKER_POOL`, populating
  `PARSED_MODULE_CACHE` for shared component imports (`modules.rs`), and
  first-touch allocator page faults.
* **What the `thread` phase (`46–64 µs` per route) measures:** Because warm
  compiles reuse a persistent worker thread from `COMPILE_WORKER_POOL`, `thread`
  (`total - in_thread`) measures the channel round-trip to the worker plus
  dropping the `Lowerer` and the root `UIScreen` `upb_Arena` chain after
  `Phase::Serialize` finishes (including arenas fused from repeated `UINode`
  children, repeated `Expr` arguments, and `Action` entries).

When modifying the compiler pipeline, re-run `bench/run.py --phases` before and
after the change on `-c opt` binaries and include the comparison in the commit
message.
