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

load("@rules_python//python:defs.bzl", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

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
    ]),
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

rust_library(
    name = "aether_flutter_compiler",
    srcs = glob(["src/**/*.rs"]),
    compile_data = glob([
        "lib/**/*.dart",
        "testdata/stock_apis/*.dart",
    ]),
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/wire:aether_wire",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
    ],
)

rust_binary(
    name = "dartc",
    srcs = ["tools/dartc.rs"],
    edition = "2021",
    deps = [
        ":aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "@crate_index//:serde_json",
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
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "@crate_index//:serde_json",
    ],
)

rust_test(
    name = "doc_snippets_test",
    srcs = ["tests/doc_snippets_test.rs"],
    data = ["//apps/aetherux:corpus_sources"],
    edition = "2021",
    env = {
        "AETHER_APP_ROOT": "apps/aetherux",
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
        "AETHER_ROOT": "aether_ux",
        "AETHER_APP_ROOT": "apps/aetherux",
        "AETHER_DART_GOLDEN_DIR": "compilers/flutter/testdata/golden",
        "AETHER_JSX_GOLDEN_DIR": "compilers/jsx/testdata/golden",
        "AETHER_TEMPLATE_ROOT": "apps/templates/blank",
    },
    deps = [
        ":aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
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
    deps = [
        "//compilers/tests:ui_parity",
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)
