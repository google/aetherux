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

load("//build_defs:rust.bzl", "rust_binary", "rust_test")
load("//build_defs:typescript.bzl", "disable_taze")
load(
    "//native_views:d3-live/engine.bzl",
    "CHART_LIVE_AI_RUST",
    "D3_LIVE_AUTHORING_SKILL",
    "D3_LIVE_CLI_RUST",
    "D3_LIVE_RUST",
)

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

disable_taze(reason = "Standalone OSS Node 22 evaluation harness; not compiled by ts_library.")

rust_binary(
    name = "seed_d2c_mocks",
    srcs = ["tools/seed_d2c_mocks.rs"],
    data = ["//core:hermetic_test_fonts"],
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "//tools:aether_mock_inspect",
        "//tools:aether_render_lib",
    ],
)

rust_test(
    name = "seed_d2c_mocks_test",
    size = "medium",
    crate = ":seed_d2c_mocks",
    data = ["//core:hermetic_test_fonts"],
)

rust_binary(
    name = "seed_tutorial_evals",
    srcs = ["tools/seed_tutorial_evals.rs"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "//deps/proto:protobuf_rust",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//tools:aether_mock_inspect",
        "//tools:aether_render_lib",
    ],
)

rust_test(
    name = "seed_tutorial_evals_test",
    size = "medium",
    crate = ":seed_tutorial_evals",
    data = [
        "//apps/aetherux:corpus_sources",
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
    ],
)

D3_EVAL_DATA = ["d3_live/corpus.json"] + glob(["d3_live/references/*.png"])

D3_EVAL_ENV = {"D3_LIVE_SKILL_MD": "$(execpath " + D3_LIVE_AUTHORING_SKILL + ")"}

# D3-Live benchmark: deterministic scorer (default) and LLM runner (`--generate`).
rust_binary(
    name = "d3_eval_scorer",
    srcs = [
        "tools/d3_evals/report.rs",
        "tools/d3_evals/runner.rs",
        "tools/d3_evals/symbols.rs",
        "tools/score_d3_evals.rs",
    ],
    compile_data = [D3_LIVE_AUTHORING_SKILL],
    crate_root = "tools/score_d3_evals.rs",
    data = D3_EVAL_DATA,
    edition = "2021",
    rustc_env = D3_EVAL_ENV,
    deps = [
        CHART_LIVE_AI_RUST,
        D3_LIVE_CLI_RUST,
        D3_LIVE_RUST,
        "//deps/rust:serde",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "d3_eval_scorer_test",
    size = "medium",
    compile_data = [D3_LIVE_AUTHORING_SKILL],
    crate = ":d3_eval_scorer",
    data = D3_EVAL_DATA,
    rustc_env = D3_EVAL_ENV,
)

filegroup(
    name = "oss_sources",
    srcs = glob(
        [
            "**/*.dart",
            "**/*.json",
            "**/*.kt",
            "**/*.md",
            "**/*.png",
            "**/*.rs",
            "**/*.swift",
            "**/*.ts",
            "**/*.tsx",
            "**/*.txt",
            "BUILD",
        ],
        exclude = [
            "node_modules/**",
            "results/**",
        ],
    ),
)
