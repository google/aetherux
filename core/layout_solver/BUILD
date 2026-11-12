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

exports_files(["README.md"])

# The shared structural layout solver (flexbox + 1x1 overlay). A pure function
# over `ComputedLayout` slices and a `LayoutHost` measure trait: it knows
# nothing about `UpbNodeTree`, protos, JNI or Swift, so it builds and tests
# hermetically. The core links it and owns the tree adapter and the FFI.
rust_library(
    name = "aether_layout_solver",
    srcs = glob(["src/**/*.rs"]),
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        # Only for the shared `FlexAxis` / `JustifyContent` / `AlignItems`
        # vocabulary (plan P5); the solver never parses style strings itself.
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether_layout_solver_test",
    crate = ":aether_layout_solver",
    edition = "2021",
)

# Lays out every Tier A case of the cross-platform flex corpus and compares
# with the headless-Chromium bounds recorded in it (README.md §8).
rust_test(
    name = "aether_layout_solver_corpus_test",
    srcs = ["tests/corpus_test.rs"],
    compile_data = ["//conformance:testdata/flex_layout_corpus.json"],
    edition = "2021",
    deps = [
        ":aether_layout_solver",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/style_kv:aether_style_kv",
        "@crate_index//:serde_json",
    ],
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
