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

exports_files(["testdata/select_cases.json"])

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# Bring-your-own-model AI shared by the d3-live and mermaid-live CLIs and FFI libraries. Never
# linked into Aether clients (Aether apps use the web `d3-live/ai` plugin or their own host).
rust_library(
    name = "chart_live_ai",
    srcs = glob(["src/**/*.rs"]),
    compile_data = ["testdata/select_cases.json"],
    edition = "2021",
    deps = ["//deps/rust:serde_json"],
)

rust_test(
    name = "chart_live_ai_test",
    size = "small",
    compile_data = ["testdata/select_cases.json"],
    crate = ":chart_live_ai",
    edition = "2021",
)
