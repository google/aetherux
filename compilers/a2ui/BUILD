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

# A2UI v1.0 -> Aether UIScreen compiler (single pass, zero copy, one arena).

load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

rust_library(
    name = "aether_a2ui_compiler",
    srcs = [
        "src/action.rs",
        "src/catalog.rs",
        "src/controls.rs",
        "src/data.rs",
        "src/diag.rs",
        "src/diff.rs",
        "src/expr.rs",
        "src/express.rs",
        "src/ffi.rs",
        "src/json.rs",
        "src/lib.rs",
        "src/lower.rs",
        "src/markdown.rs",
        "src/model.rs",
        "src/session.rs",
        "src/tests.rs",
    ],
    compile_data = [":testdata"],
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# The unit and end-to-end tests live in `src/` behind `#[cfg(test)]`; this
# compiles the library's own crate with `--test` (see compilers/md/BUILD).
rust_test(
    name = "aether_a2ui_compiler_test",
    size = "small",
    crate = ":aether_a2ui_compiler",
    edition = "2021",
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//deps/rust:serde_json",
    ],
)

# Restaurant Finder (list, booking, confirmation) and a contact form covering
# the rest of the v1.0 basic catalog.
filegroup(
    name = "testdata",
    srcs = glob(["testdata/*.a2ui.json*"]),
)

# `a2uic`: compiles `.a2ui.json` / `.a2ui.jsonl` files to `UIScreen` protobufs
# (or text protos) for inspection, goldens and AOT bundling.
rust_binary(
    name = "a2uic",
    srcs = ["tools/a2uic.rs"],
    edition = "2021",
    deps = [
        ":aether_a2ui_compiler",
        "//common:aether_common",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob(["src/**/*.rs"]),
)
