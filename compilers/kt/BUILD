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
load("//tools/build_defs/kotlin:rules.bzl", "kt_jvm_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "llm_docs",
    srcs = [
        "docs/authoring_compose.md",
        "docs/llms-compose.txt",
    ],
)

# The one LiteralValue converter shared by the DSL and Android host tests
# (conformance/STATE_SEMANTICS.md §1).
kt_jvm_library(
    name = "literal_values",
    srcs = ["src/literal/AetherLiterals.kt"],
    disable_lint_checks = ["PackageName"],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//protocol/wire:upb_kotlin_proto",
    ],
)

# Core Kotlin DSL library for IDE completion and JVM host tests
kt_jvm_library(
    name = "aether_dsl",
    srcs = glob(["lib/*.kt"]),
    disable_lint_checks = ["PackageName"],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        ":literal_values",
        "//protocol/wire:upb_kotlin_proto",
        "//third_party/java/androidx/compose/runtime:runtime-desktop",
    ],
)

rust_library(
    name = "aether_compose_compiler",
    srcs = glob(["src/**/*.rs"]),
    compile_data = [
        "//core:styles/icons.json",
    ],
    data = [
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/styles:aether_styles",
        "//protocol:aether_literal_json",
        "@googleapis//google/api/expr/v1alpha1:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/wire:aether_wire",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
    ],
)

alias(
    name = "aether_kt_compiler",
    actual = ":aether_compose_compiler",
)

rust_binary(
    name = "kotlin_compiler",
    srcs = ["tools/ktc.rs"],
    data = [
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        ":aether_compose_compiler",
        "//compilers/jsx:aether_compiler",
        "@crate_index//:serde_json",
    ],
)

alias(
    name = "ktc",
    actual = ":kotlin_compiler",
)

rust_test(
    name = "aether_compose_compiler_test",
    size = "small",
    crate = ":aether_compose_compiler",
    edition = "2021",
)

rust_test(
    name = "verify_compose_errors_test",
    size = "small",
    srcs = ["tests/verify_compose_errors_test.rs"],
    edition = "2021",
    deps = [
        ":aether_compose_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
    ],
)

rust_test(
    name = "compose_golden_test",
    size = "medium",
    srcs = ["tests/compose_golden_test.rs"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    edition = "2021",
    env = {
        "AETHER_ROOT": "aether_ux",
        "AETHER_APP_ROOT": "apps/aetherux",
        "AETHER_JSX_GOLDEN_DIR": "compilers/jsx/testdata/golden",
        "AETHER_TEMPLATE_ROOT": "apps/templates/blank",
    },
    deps = [
        ":aether_compose_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
    ],
)

alias(
    name = "kt_golden_test",
    actual = ":compose_golden_test",
)

py_test(
    name = "verify_compose_parity_test",
    size = "medium",
    srcs = ["tests/verify_compose_parity.py"],
    data = [
        "testdata/render_parity_ratchet.json",
        ":kotlin_compiler",
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux:dist",
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    main = "tests/verify_compose_parity.py",
    deps = [
        "//compilers/tests:ui_parity",
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)

filegroup(
    name = "oss_sources",
    srcs = glob([
        "docs/**",
        "lib/*.kt",
        "src/**/*.kt",
        "src/**/*.rs",
        "tests/*.py",
        "tests/*.rs",
        "tools/*.rs",
    ]) + [
        "AGENTS.md",
        "README.md",
        "defs.bzl",
    ],
)

exports_files([
    "BUILD",
    "README.md",
])
