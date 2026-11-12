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
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# The per-node render-flag bit layout and its pure computation over a
# `UINodeView`. The core indexes every node through it (`upb_node_tree.rs`
# re-exports it) and the web SSR runs it when planning lazy scrolling, so
# mobile and web derive identical flags from the same proto.
rust_library(
    name = "aether_render_flags",
    srcs = glob(["src/**/*.rs"]),
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether_render_flags_test",
    crate = ":aether_render_flags",
    edition = "2021",
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
