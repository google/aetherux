# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""Where `@aether/d3-live` finds the standalone `d3-live` engine (`chart_live/`).

This file is the single seam in `native_views/` and `compilers/jsx/` that names
`chart_live/` targets.
"""

D3_LIVE_ROOT = "//chart_live"

# Hosted IIFE bundle (`globalThis.D3LiveEngine`, ~63 KiB gz) evaluated inside
# Aether's single Boa runtime (`core/src/script_modules.rs`) and sandboxed web
# iframes, plus 7 on-demand specialist chunks (< 14 KiB gz each).
D3_LIVE_ENGINE_BUNDLE = D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_engine"
D3_LIVE_ENGINE_REQUIREMENTS = D3_LIVE_ROOT + "/packages/d3-live:engine-requirements.json"

D3_LIVE_CHUNK_IDS = (
    "geo",
    "chromatic",
    "delaunay",
    "hierarchy",
    "force",
    "behaviors",
    "data",
)

D3_LIVE_CHUNK_IIFE = {
    chunk_id: D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_chunk_" + chunk_id
    for chunk_id in D3_LIVE_CHUNK_IDS
}

D3_LIVE_CHUNK_ESM = {
    chunk_id: D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_chunk_" + chunk_id + "_esm"
    for chunk_id in D3_LIVE_CHUNK_IDS
}

# Web ESM bundles + lazy IIFE/ESM chunks staged under `web.vendor`.
D3_LIVE_WEB_ESM = D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_esm"
D3_LIVE_ELEMENT_ESM = D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_element"
D3_LIVE_WEB_CHUNKS = {
    "d3-live-chunk-" + chunk_id + ".min.js": D3_LIVE_CHUNK_IIFE[chunk_id]
    for chunk_id in D3_LIVE_CHUNK_IDS
} | {
    "d3-live-chunk-" + chunk_id + ".min.mjs": D3_LIVE_CHUNK_ESM[chunk_id]
    for chunk_id in D3_LIVE_CHUNK_IDS
}

# Engine-free selection, focus ring and pointer helpers (`d3-live-interaction.min.mjs`) used by
# `<ae-d3-live>`, which runs the engine in a sandboxed iframe.
D3_LIVE_INTERACTION_ESM = D3_LIVE_ROOT + "/packages/d3-live:compile_d3_live_interaction"

# Native kernels (Delaunay, contours) as the Boa-free C ABI v1 kernel extension `d3-live`, bound
# into the module's realm by Aether's single Boa (`core/src/script_kernels.rs`):
# `libd3_live_kernels_shared.so` on Android, a static library behind the `D3LiveKernelsC` header
# on iOS. Without them the module runs upstream D3 unaccelerated.
D3_LIVE_KERNELS_SHARED = D3_LIVE_ROOT + "/crates/d3-kernels:d3_live_kernels_shared"

# The `D3LiveKernelsC` Clang module (`module_name`).
D3_LIVE_IOS_KERNELS_C = D3_LIVE_ROOT + "/crates/d3-kernels:D3LiveKernelsC"

# Standalone Rust crate used ONLY at build time by `compilers/jsx` for Tier-1
# static lowering to `NodeType::Svg` (never linked into Aether client binaries).
D3_LIVE_RUST = D3_LIVE_ROOT + "/crates/d3-live:d3_live"

# Eval tooling only (`evals/`): the d3-live CLI library, the bring-your-own-model AI crate and
# the authoring skill. Never a dependency of an Aether client.
D3_LIVE_CLI_RUST = D3_LIVE_ROOT + "/crates/d3-cli:d3_live_cli"
CHART_LIVE_AI_RUST = D3_LIVE_ROOT + "/crates/chart-ai:chart_live_ai"
D3_LIVE_AUTHORING_SKILL = D3_LIVE_ROOT + ":skills/d3-live-authoring/SKILL.md"
