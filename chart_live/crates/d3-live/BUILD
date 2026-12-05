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

load("//build_defs:rust.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

PKG = "//chart_live/packages/d3-live:"

ENGINE_BUNDLE = PKG + "compile_d3_live_engine"

CHUNK_NAMES = [
    "geo",
    "chromatic",
    "delaunay",
    "hierarchy",
    "force",
    "behaviors",
    "data",
]

CHUNK_BUNDLES = [PKG + "compile_d3_live_chunk_" + c for c in CHUNK_NAMES]

ENGINE_AND_CHUNKS = [ENGINE_BUNDLE] + CHUNK_BUNDLES

CORE_BUNDLE = PKG + "compile_d3_live_core"

SAMPLE_CHART_BUNDLE = PKG + "compile_d3_live_sample_chart"

D3_ENV = {
    "CARGO_PKG_VERSION": "0.1.0",
    "D3_LIVE_ENGINE_BUNDLE": "$(execpath " + ENGINE_BUNDLE + ")",
} | {
    "D3_LIVE_CHUNK_" + c.upper(): "$(execpath " + PKG + "compile_d3_live_chunk_" + c + ")"
    for c in CHUNK_NAMES
}

# Standalone Rust D3-Live engine wrapping `d3-live-engine.min.js` + lazy chunks on Boa + `chart-accel`.
rust_library(
    name = "d3_live",
    srcs = glob(["src/**/*.rs"]),
    compile_data = ENGINE_AND_CHUNKS,
    crate_features = ["embedded-bundle"],
    edition = "2021",
    rustc_env = D3_ENV,
    deps = [
        "//chart_live/crates/chart-accel:chart_live_accel",
        "//chart_live/crates/chart-scene:chart_live_scene",
        "//deps/rust:boa_engine",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "d3_live_unit_test",
    size = "small",
    # The bundles come with the crate's `compile_data`.
    crate = ":d3_live",
    crate_features = ["embedded-bundle"],
    edition = "2021",
    rustc_env = D3_ENV,
)

rust_test(
    name = "d3_live_gallery_test",
    size = "medium",
    srcs = ["tests/gallery_snapshots.rs"],
    compile_data = ENGINE_AND_CHUNKS + [
        CORE_BUNDLE,
        SAMPLE_CHART_BUNDLE,
    ],
    edition = "2021",
    rustc_env = D3_ENV | {
        "D3_LIVE_CORE_BUNDLE": "$(execpath " + CORE_BUNDLE + ")",
        "D3_LIVE_SAMPLE_CHART_BUNDLE": "$(execpath " + SAMPLE_CHART_BUNDLE + ")",
    },
    deps = [
        ":d3_live",
        "//chart_live/crates/chart-scene:chart_live_scene",
        "//deps/rust:miniz_oxide",
        "//deps/rust:serde_json",
    ],
)

AI_IIFE = PKG + "compile_d3_live_ai_iife"

SELECT_CASES = "//chart_live/crates/chart-ai:testdata/select_cases.json"

# The web AI bundle's talk-to-select (TypeScript) answers the shared cases exactly like
# `chart-live-ai` (Rust).
rust_test(
    name = "d3_live_ai_parity_test",
    size = "small",
    srcs = ["tests/ai_parity.rs"],
    compile_data = [
        AI_IIFE,
        SELECT_CASES,
    ],
    edition = "2021",
    rustc_env = {
        "D3_LIVE_AI_IIFE": "$(execpath " + AI_IIFE + ")",
        "SELECT_CASES": "$(execpath " + SELECT_CASES + ")",
    },
    deps = [
        "//chart_live/crates/chart-ai:chart_live_ai",
        "//deps/rust:boa_engine",
        "//deps/rust:serde_json",
    ],
)

CONFORMANCE = PKG + "conformance/"

# The engine must expose D3 v7's whole surface and match real D3 on every differential case.
rust_test(
    name = "d3_live_conformance_test",
    size = "medium",
    srcs = ["tests/conformance.rs"],
    compile_data = ENGINE_AND_CHUNKS + [
        CONFORMANCE + "allowlist.json",
        CONFORMANCE + "cases.json",
        CONFORMANCE + "d3-v7-surface.json",
        CONFORMANCE + "goldens.json",
        CONFORMANCE + "probe.js",
    ],
    edition = "2021",
    rustc_env = D3_ENV | {
        "D3_CONFORMANCE_ALLOWLIST": "$(execpath " + CONFORMANCE + "allowlist.json)",
        "D3_CONFORMANCE_CASES": "$(execpath " + CONFORMANCE + "cases.json)",
        "D3_CONFORMANCE_GOLDENS": "$(execpath " + CONFORMANCE + "goldens.json)",
        "D3_CONFORMANCE_PROBE": "$(execpath " + CONFORMANCE + "probe.js)",
        "D3_CONFORMANCE_SURFACE": "$(execpath " + CONFORMANCE + "d3-v7-surface.json)",
    },
    deps = [
        ":d3_live",
        "//deps/rust:serde_json",
    ],
)
