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

# The shared lazy-scroll planner: which vertical ScrollViews render lazily and
# what their lazy items are (a port of Android's `planLazyScrollItems`). A pure
# function over a `LazyScrollHost` trait: it knows nothing about `UpbNodeTree`,
# protos, JNI, Swift or the DOM, so it builds and tests hermetically. The core
# links it and owns the `UpbNodeTree` adapter (`core/src/lazy_scroll_host.rs`).
rust_library(
    name = "aether_lazy_scroll",
    srcs = glob(["src/**/*.rs"]),
    crate_root = "src/lib.rs",
    edition = "2021",
)

rust_test(
    name = "aether_lazy_scroll_test",
    crate = ":aether_lazy_scroll",
    edition = "2021",
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
