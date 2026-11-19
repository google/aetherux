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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# The font PNG output builds in (Cargo builds use the system's fonts instead).
FONT = "//third_party/googlefonts/api/apache/roboto:Roboto-Regular_ttf"

CLI_DEPS = [
    "//chart_live/crates/chart-scene:chart_live_scene",
    "//chart_live/crates/mermaid-live:mermaid_live",
    "@crate_index//:miniz_oxide",
    "@crate_index//:resvg",
    "@crate_index//:serde_json",
]

# rules_rust expands `$(execpath)` in `rustc_env` to an absolute path, which
# `include_bytes!` reads as is.
CLI_ENV = {
    "CARGO_PKG_VERSION": "0.1.0",
    "MERMAID_LIVE_FONT": "$(execpath " + FONT + ")",
}

# The mermaid-live command line and MCP server, as a library (tests, embedding).
rust_library(
    name = "mermaid_live_cli",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    compile_data = [FONT],
    crate_features = [
        "embedded-font",
        "png",
    ],
    edition = "2021",
    rustc_env = CLI_ENV,
    deps = CLI_DEPS,
)

# `mermaid-live`.
rust_binary(
    name = "mermaid_live_bin",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [":mermaid_live_cli"],
)

rust_test(
    name = "mermaid_live_cli_test",
    size = "small",
    compile_data = [FONT],
    crate = ":mermaid_live_cli",
    crate_features = [
        "embedded-font",
        "png",
    ],
    edition = "2021",
    rustc_env = CLI_ENV,
)
