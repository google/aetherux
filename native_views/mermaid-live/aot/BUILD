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
load("//native_views:mermaid-live/engine.bzl", "MERMAID_LIVE_COMPILER")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# `@aether/mermaid-live`'s ahead-of-time compiler (manifest `aot`), linked into
# Aether's compilers through `native_views:aether_native_view_aot_registry`.
rust_library(
    name = "mermaid_live_aot",
    srcs = ["lib.rs"],
    edition = "2021",
    deps = [
        MERMAID_LIVE_COMPILER,
        "//deps/rust:serde_json",
        "//native_views/aot_api:aether_native_view_aot",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

rust_test(
    name = "mermaid_live_aot_test",
    size = "small",
    crate = ":mermaid_live_aot",
    edition = "2021",
)
