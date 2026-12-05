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

load("//build_defs:android.bzl", "android_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:python.bzl", "py_test")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")
load("//build_defs:testing.bzl", "build_test")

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

# The Aether-only Compose APIs (package `com.google.aetherux`), compiled against real
# AndroidX Compose so a screen type-checks in an editor exactly as it would in an Android
# app. Nothing depends on them: `aether_compose_compiler` reads screen source directly.
# Each native view package's stub comes from its folder (`native_views/<pkg>/dialects/`),
# gathered into one file here (Kotlin sources must live in the library's package).
genrule(
    name = "native_view_stubs",
    srcs = ["//native_views:compose_dialect_stubs"],
    outs = ["NativeViewStubs.kt"],
    cmd = """
    out=$@
    {
      echo '// Generated from native_views/*/dialects/*.kt. Do not edit.'
      echo '@file:Suppress("UNUSED_PARAMETER")'
      echo 'package com.google.aetherux'
      echo 'import androidx.compose.runtime.Composable'
      echo 'import androidx.compose.ui.Modifier'
      for f in $$(echo $(SRCS) | tr ' ' '\\n' | sort); do
        echo
        awk 'body || !/^(\\/\\/|@file:|package |import |[[:space:]]*$$)/ { body = 1; print }' $$f
      done
    } > $$out
    """,
)

android_library(
    name = "aether_stubs",
    srcs = glob(["lib/*.kt"]) + [":native_view_stubs"],
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_navigation_common",
        "//deps/java:androidx_navigation_compose",
        "//deps/java:androidx_navigation_runtime",
    ],
)

# The blank app template, compiled against `:aether_stubs` and real AndroidX Compose: the
# Compose screen `aether init` hands a developer must type-check as an Android app would.
# (Kotlin rules take sources from their own package only, hence the copy.)
genrule(
    name = "blank_template_kt_srcs",
    srcs = [
        "//apps/templates/blank:src/components/GreetingCard.kt",
        "//apps/templates/blank:src/index.kt",
    ],
    outs = [
        "blank_template/GreetingCard.kt",
        "blank_template/index.kt",
    ],
    cmd = "cp $(location //apps/templates/blank:src/components/GreetingCard.kt) $(location blank_template/GreetingCard.kt) && " +
          "cp $(location //apps/templates/blank:src/index.kt) $(location blank_template/index.kt)",
)

android_library(
    name = "blank_template_typecheck",
    srcs = [":blank_template_kt_srcs"],
    # A route file has no package (its path is its route).
    disable_lint_checks = [
        "DefaultPackage",
        "PackageName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        ":aether_stubs",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_material_icons_core",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
)

# Test-only Media3 API signatures so `:aether_api_typecheck` verifies stock ExoPlayer,
# PlayerSurface, and PlayerView call shapes against AndroidX Compose without shipping
# `androidx.media3.*` symbols inside `:aether_stubs`.
android_library(
    name = "media3_typecheck_stubs",
    testonly = True,
    srcs = glob(["testdata/typecheck/media3/*.kt"]),
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
    ],
)

# Test-only Google code scanner signatures (`GmsBarcodeScanning`, `Barcode`, `Task`) so
# `:aether_api_typecheck` verifies the documented scanner call shape.
android_library(
    name = "codescanner_typecheck_stubs",
    testonly = True,
    srcs = glob(["testdata/typecheck/codescanner/*.kt"]),
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
)

# Every family of Aether-only API, written as the authoring docs teach it, next to wildcard
# stock Compose imports: catches stub drift from the docs and ambiguity with stock overloads.
android_library(
    name = "aether_api_typecheck",
    testonly = True,
    srcs = ["testdata/typecheck/AetherApiSample.kt"],
    # Wildcard imports are the point: they put every stock and Aether overload in scope.
    disable_lint_checks = [
        "PackageName",
        "SetJavaScriptEnabled",
        "WildcardImport",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        ":aether_stubs",
        ":codescanner_typecheck_stubs",
        ":media3_typecheck_stubs",
        "//deps/java:androidx_compose_animation_animation_core",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
)

build_test(
    name = "aether_stubs_build_test",
    targets = [
        ":aether_api_typecheck",
        ":aether_stubs",
        ":blank_template_typecheck",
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
        "//common/material_icons:aether_material_icons",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/styles:aether_styles",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/wire:aether_wire",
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
        "//deps/rust:serde_json",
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
        "//common:aether_common",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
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
        "AETHER_ROOT": project_path(),
        "AETHER_APP_ROOT": project_path("apps/aetherux"),
        "AETHER_JSX_GOLDEN_DIR": project_path("compilers/jsx/testdata/golden"),
        "AETHER_TEMPLATE_ROOT": project_path("apps/templates/blank"),
    },
    deps = [
        ":aether_compose_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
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
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

filegroup(
    name = "oss_sources",
    srcs = glob([
        "docs/**",
        "lib/*.kt",
        "src/**/*.rs",
        "testdata/**/*",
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

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob([
        "lib/**/*.kt",
        "src/**/*.rs",
    ]),
)
