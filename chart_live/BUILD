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

load("@rules_python//python:defs.bzl", "py_test")
load("//tools/build_defs/license:license.bzl", "license")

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

exports_files(["LICENSE"])

# Every file the open-source export copies (tools/release_to_oss.py).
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
        "//chart_live/crates/chart-scene:oss_sources",
        "//chart_live/crates/mermaid-cli:oss_sources",
        "//chart_live/crates/mermaid-compiler:oss_sources",
        "//chart_live/crates/mermaid-ffi:oss_sources",
        "//chart_live/crates/mermaid-live:oss_sources",
        "//chart_live/mobile:oss_sources",
    ],
)

# The targets the firewall checks. A new crate adds its targets here.
CHART_LIVE_TARGETS = [
    "//chart_live/crates/chart-scene:chart_live_scene",
    "//chart_live/crates/chart-scene:chart_live_scene_test",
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
    "//chart_live/mobile:MermaidLive",
    "//chart_live/mobile:MermaidLiveC",
    "//chart_live/mobile:chartlive_compose",
    "//chart_live/mobile:chartlive_compose_sample",
    "//chart_live/mobile:chartlive_core_android",
    "//chart_live/mobile:mermaid_live_ffi",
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
        # Third-party code, build toolchains (`//tools/`, `//buildenv/platforms/`, `//devtools/rust/`)
        # and Guava, which third-party Kotlin pulls in: nothing from Aether.
        "CHART_LIVE_EXTERNAL_PREFIXES": ",".join([
            "//third_party/",
            "@",
            "//tools/",
            "//buildenv/platforms/",
            "//devtools/rust/",
            "//devtools/rust:",
            "//java/com/google/common",
        ]),
        "CHART_LIVE_PACKAGE": package_name(),
    },
    main = "tests/firewall_test.py",
)
