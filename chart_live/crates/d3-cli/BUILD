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

load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

FONT = "//fonts:RobotoStatic-Regular.ttf"

CLI_DEPS = [
    "//chart_live/crates/chart-ai:chart_live_ai",
    "//chart_live/crates/chart-scene:chart_live_scene",
    "//chart_live/crates/chart-share:chart_live_share",
    "//chart_live/crates/d3-live:d3_live",
    "//deps/rust:resvg",
    "//deps/rust:serde_json",
]

CLI_ENV = {
    "CARGO_PKG_VERSION": "0.1.0",
    "D3_LIVE_FONT": "$(execpath " + FONT + ")",
}

rust_library(
    name = "d3_live_cli",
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

rust_binary(
    name = "d3_live_bin",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [":d3_live_cli"],
)

rust_test(
    name = "d3_live_cli_test",
    size = "small",
    compile_data = [FONT],
    crate = ":d3_live_cli",
    crate_features = [
        "embedded-font",
        "png",
    ],
    edition = "2021",
    rustc_env = CLI_ENV,
)
