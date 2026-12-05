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

load("//build_defs:config.bzl", "project_path")
load("//build_defs:python.bzl", "py_test")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "README.md",
    "AGENTS.md",
] + glob([
    "lib/*.dart",
    "testdata/stock_apis/*.dart",
]))

filegroup(
    name = "llm_docs",
    srcs = glob([
        "docs/**/*.md",
        "docs/**/*.txt",
        "lib/**/*.dart",
    ]) + ["//native_views:flutter_dialect_stubs"],
)

filegroup(
    name = "oss_sources",
    srcs = glob([
        "BUILD",
        "README.md",
        "AGENTS.md",
        "defs.bzl",
        "docs/**/*",
        "lib/**/*.dart",
        "src/**/*.rs",
        "tools/**/*.rs",
        "tests/**/*",
        "testdata/**/*",
    ]),
)

# Every native view package's Flutter stub (`native_views/<pkg>/dialects/`), in one file.
_DIALECT_STUBS = "//native_views:flutter_dialect_stubs_bundle"

rust_library(
    name = "aether_flutter_compiler",
    srcs = glob(["src/**/*.rs"]),
    compile_data = glob([
        "lib/**/*.dart",
        "testdata/stock_apis/*.dart",
    ]) + [_DIALECT_STUBS],
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_env = {"AETHER_FLUTTER_DIALECT_STUBS": "$(execpath " + _DIALECT_STUBS + ")"},
    deps = [
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/jsx:aether_compiler",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/wire:aether_wire",
    ],
)

rust_binary(
    name = "dartc",
    srcs = ["tools/dartc.rs"],
    edition = "2021",
    deps = [
        ":aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_flutter_compiler_test",
    crate = ":aether_flutter_compiler",
)

rust_test(
    name = "verify_dart_errors_test",
    srcs = ["tests/verify_dart_errors_test.rs"],
    edition = "2021",
    deps = [
        ":aether_flutter_compiler",
        "//common:aether_common",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

rust_test(
    name = "doc_snippets_test",
    srcs = ["tests/doc_snippets_test.rs"],
    data = ["//apps/aetherux:corpus_sources"],
    edition = "2021",
    env = {
        "AETHER_APP_ROOT": project_path("apps/aetherux"),
    },
    deps = [":aether_flutter_compiler"],
)

rust_test(
    name = "dart_golden_test",
    # Compiles every Flutter route twice; it runs 2-4 minutes on Forge.
    timeout = "long",
    srcs = ["tests/dart_golden_test.rs"],
    data = glob(
        ["testdata/golden/**/*.pb"],
        allow_empty = True,
    ) + [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/flutter:flutter_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    edition = "2021",
    env = {
        "AETHER_ROOT": project_path(),
        "AETHER_APP_ROOT": project_path("apps/aetherux"),
        "AETHER_DART_GOLDEN_DIR": project_path("compilers/flutter/testdata/golden"),
        "AETHER_JSX_GOLDEN_DIR": project_path("compilers/jsx/testdata/golden"),
        "AETHER_TEMPLATE_ROOT": project_path("apps/templates/blank"),
    },
    deps = [
        ":aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

py_test(
    name = "verify_dart_parity_test",
    size = "medium",
    srcs = ["tests/verify_dart_parity.py"],
    data = glob(
        ["testdata/golden/**/*.pb"],
        allow_empty = True,
    ) + [
        "testdata/render_parity_ratchet.json",
        ":dartc",
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux:dist",
        "//apps/aetherux/src/flutter:flutter_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    main = "tests/verify_dart_parity.py",
    type_checking = True,
    deps = [
        "//compilers/tests:ui_parity",
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob([
        "lib/**/*.dart",
        "src/**/*.rs",
    ]),
)
