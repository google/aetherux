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

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["README.md"])

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# Standalone, zero-dependency, pure-std Mermaid-to-SVG compiler crate. Nothing under
# `chart_live/` may depend on Aether (`chart_live/tests/firewall_test.py`).
rust_library(
    name = "mermaid_live_compiler",
    srcs = glob(["src/**/*.rs"]),
    edition = "2021",
    deps = [],
)

rust_test(
    name = "mermaid_live_compiler_test",
    size = "small",
    crate = ":mermaid_live_compiler",
    edition = "2021",
)
