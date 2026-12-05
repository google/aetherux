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

load("//build_defs:license.bzl", "license")
load("//build_defs:python.bzl", "py_test")
load("//deps:external.bzl", "EXTERNAL_LABEL_PREFIXES")

licenses(["notice"])

package(
    default_applicable_licenses = [":license"],
    default_visibility = ["//visibility:public"],
)

# chart_live (Mermaid-Live, later D3-Live) is incubated here and will move to its own
# repository: nothing under chart_live/ may depend on Aether.
license(
    name = "license",
    package_name = "chart_live",
)

exports_files([
    "LICENSE",
    "skills/d3-live-authoring/SKILL.md",
])

# Every file chart_live releases as source.
filegroup(
    name = "oss_sources",
    srcs = glob(
        ["**/*"],
        exclude = [
            "**/*.orig",
            "**/node_modules/**",
            "**/target/**",
        ],
    ) + [
        "//chart_live/crates/chart-accel:oss_sources",
        "//chart_live/crates/chart-ai:oss_sources",
        "//chart_live/crates/chart-cli:oss_sources",
        "//chart_live/crates/chart-scene:oss_sources",
        "//chart_live/crates/chart-share:oss_sources",
        "//chart_live/crates/d3-cli:oss_sources",
        "//chart_live/crates/d3-ffi:oss_sources",
        "//chart_live/crates/d3-kernels:oss_sources",
        "//chart_live/crates/d3-live:oss_sources",
        "//chart_live/crates/mermaid-cli:oss_sources",
        "//chart_live/crates/mermaid-compiler:oss_sources",
        "//chart_live/crates/mermaid-ffi:oss_sources",
        "//chart_live/crates/mermaid-live:oss_sources",
        "//chart_live/mobile:oss_sources",
        "//chart_live/packages/chart-live:oss_sources",
        "//chart_live/packages/d3-live:oss_sources",
    ],
)

# The targets the firewall checks. A new crate adds its targets here.
CHART_LIVE_TARGETS = [
    "//chart_live/crates/chart-accel:chart_live_accel",
    "//chart_live/crates/chart-accel:chart_live_accel_test",
    "//chart_live/crates/chart-ai:chart_live_ai",
    "//chart_live/crates/chart-ai:chart_live_ai_test",
    "//chart_live/crates/chart-cli:chart_live_bin",
    "//chart_live/crates/chart-cli:chart_live_cli",
    "//chart_live/crates/chart-cli:chart_live_cli_test",
    "//chart_live/crates/chart-scene:chart_live_scene",
    "//chart_live/crates/chart-scene:chart_live_scene_test",
    "//chart_live/crates/chart-share:chart_live_share",
    "//chart_live/crates/chart-share:chart_live_share_test",
    "//chart_live/crates/d3-cli:d3_live_bin",
    "//chart_live/crates/d3-cli:d3_live_cli",
    "//chart_live/crates/d3-cli:d3_live_cli_test",
    "//chart_live/crates/d3-ffi:d3_live_ffi",
    "//chart_live/crates/d3-ffi:d3_live_ffi_c",
    "//chart_live/crates/d3-ffi:d3_live_ffi_jni",
    "//chart_live/crates/d3-ffi:d3_live_ffi_jni_test",
    "//chart_live/crates/d3-ffi:d3_live_ffi_test",
    "//chart_live/crates/d3-ffi:d3_live_jni",
    "//chart_live/crates/d3-kernels:D3LiveKernelsC",
    "//chart_live/crates/d3-kernels:d3_live_kernels",
    "//chart_live/crates/d3-kernels:d3_live_kernels_shared",
    "//chart_live/crates/d3-kernels:d3_live_kernels_test",
    "//chart_live/crates/d3-live:d3_live",
    "//chart_live/crates/d3-live:d3_live_ai_parity_test",
    "//chart_live/crates/d3-live:d3_live_gallery_test",
    "//chart_live/crates/d3-live:d3_live_unit_test",
    "//chart_live/crates/mermaid-cli:mermaid_live_bin",
    "//chart_live/crates/mermaid-cli:mermaid_live_cli",
    "//chart_live/crates/mermaid-cli:mermaid_live_cli_test",
    "//chart_live/crates/mermaid-compiler:mermaid_live_compiler",
    "//chart_live/crates/mermaid-compiler:mermaid_live_compiler_test",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi_c",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi_jni",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi_jni_test",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi_test",
    "//chart_live/crates/mermaid-ffi:mermaid_live_ffi_wasm",
    "//chart_live/crates/mermaid-ffi:mermaid_live_jni",
    "//chart_live/crates/mermaid-ffi:mermaid_live_wasm",
    "//chart_live/crates/mermaid-live:mermaid_live",
    "//chart_live/crates/mermaid-live:mermaid_live_test",
    "//chart_live/mobile:ChartScene",
    "//chart_live/mobile:D3Live",
    "//chart_live/mobile:D3LiveC",
    "//chart_live/mobile:MermaidLive",
    "//chart_live/mobile:MermaidLiveC",
    "//chart_live/mobile:chartlive_compose",
    "//chart_live/mobile:chartlive_compose_sample",
    "//chart_live/mobile:chartlive_core_android",
    "//chart_live/mobile:d3_live_ffi",
    "//chart_live/mobile:mermaid_live_ffi",
    "//chart_live/packages/d3-live:compile_d3_live_ai",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_behaviors",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_behaviors_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_chromatic",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_chromatic_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_data",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_data_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_delaunay",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_delaunay_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_force",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_force_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_geo",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_geo_esm",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_hierarchy",
    "//chart_live/packages/d3-live:compile_d3_live_chunk_hierarchy_esm",
    "//chart_live/packages/d3-live:compile_d3_live_core",
    "//chart_live/packages/d3-live:compile_d3_live_element",
    "//chart_live/packages/d3-live:compile_d3_live_engine",
    "//chart_live/packages/d3-live:compile_d3_live_esm",
    "//chart_live/packages/d3-live:compile_d3_live_interaction",
]

genquery(
    name = "chart_live_deps_query",
    testonly = True,
    expression = "deps(set(" + " ".join(CHART_LIVE_TARGETS) + "))",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = CHART_LIVE_TARGETS,
)

py_test(
    name = "firewall_test",
    srcs = ["tests/firewall_test.py"],
    data = [":chart_live_deps_query"],
    env = {
        "CHART_LIVE_DEPS": "$(rootpath :chart_live_deps_query)",
        # The project's dependency aliases and what they resolve to: nothing from Aether.
        "CHART_LIVE_EXTERNAL_PREFIXES": ",".join(EXTERNAL_LABEL_PREFIXES),
        "CHART_LIVE_PACKAGE": package_name(),
    },
    main = "tests/firewall_test.py",
)
