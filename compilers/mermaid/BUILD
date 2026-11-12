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

# Standalone, zero-dependency, pure-std Mermaid-to-SVG compiler crate.
rust_library(
    name = "aether_mermaid_compiler",
    srcs = [
        "src/compartment.rs",
        "src/flowchart.rs",
        "src/layout.rs",
        "src/lib.rs",
        "src/palette.rs",
        "src/pie.rs",
        "src/sequence.rs",
        "src/state.rs",
        "src/svg_primitives.rs",
        "src/xychart.rs",
    ],
    edition = "2021",
    deps = [],
)

rust_test(
    name = "aether_mermaid_compiler_test",
    size = "small",
    crate = ":aether_mermaid_compiler",
    edition = "2021",
)
