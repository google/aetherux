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

load("@rules_rust//rust:defs.bzl", "rust_binary")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["README.md"])

# The warm (in-process) half of the compiler benchmark; run.py drives it next
# to the cold runs and the TypeScript baseline. Build with `-c opt` -- run.py
# refuses to report a fastbuild or debug binary. See README.md.
rust_binary(
    name = "aether_compiler_bench",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "@crate_index//:serde_json",
    ],
)
