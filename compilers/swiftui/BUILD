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

load("//build_defs:apple.bzl", "ios_build_test", "swift_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:python.bzl", "py_test")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "llm_docs",
    srcs = [
        "docs/authoring_swiftui.md",
        "docs/llms-swiftui.txt",
    ],
)

# The Aether-only SwiftUI APIs, compiled against the real iOS SDK so a screen type-checks in
# Xcode exactly as it would in an iOS app. Nothing depends on them at runtime:
# `aether_swift_compiler` reads screen source directly. `tags = ["manual"]`: Swift libraries only
# build under the iOS configuration `aether_swift_dsl_build_test` applies.
# Each native view package's views come from its folder (`native_views/<pkg>/dialects/`).
filegroup(
    name = "aether_swift_dsl_srcs",
    srcs = [
        "lib/AetherSwiftDSL.swift",
        "//native_views:swiftui_dialect_stubs",
    ],
)

swift_library(
    name = "aether_swift_dsl",
    srcs = [":aether_swift_dsl_srcs"],
    tags = ["manual"],
    deps = [
        "//deps/apple:AVFoundation",
        "//deps/apple:AVKit",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:WebKit",
    ],
)

# Every family of Aether-only API, written as the authoring docs teach it, next to stock SwiftUI,
# AVKit and WebKit: catches stub drift from the docs and ambiguity with stock overloads.
swift_library(
    name = "aether_api_typecheck",
    testonly = True,
    srcs = [
        "testdata/typecheck/AetherApiSample.swift",
        "testdata/typecheck/ScreenMetadata.swift",
        ":aether_swift_dsl_srcs",
    ],
    tags = ["manual"],
    deps = [
        "//deps/apple:AVFoundation",
        "//deps/apple:AVKit",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:VisionKit",
        "//deps/apple:WebKit",
    ],
)

ios_build_test(
    name = "aether_swift_dsl_build_test",
    minimum_os_version = "26.0",
    targets = [
        ":aether_api_typecheck",
        ":aether_swift_dsl",
    ],
)

rust_library(
    name = "aether_swift_compiler",
    srcs = glob(["src/**/*.rs"]),
    compile_data = [
        "//core:styles/icons.json",
    ],
    crate_root = "src/lib.rs",
    data = [
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/jsx:aether_compiler",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

alias(
    name = "aether_swiftui_compiler",
    actual = ":aether_swift_compiler",
)

rust_binary(
    name = "swift_compiler",
    srcs = ["tools/swc.rs"],
    data = [
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        ":aether_swift_compiler",
    ],
)

alias(
    name = "swc",
    actual = ":swift_compiler",
)

rust_test(
    name = "aether_swift_compiler_test",
    size = "small",
    crate = ":aether_swift_compiler",
    edition = "2021",
)

rust_test(
    name = "verify_swift_errors_test",
    size = "small",
    srcs = ["tests/verify_swift_errors_test.rs"],
    edition = "2021",
    deps = [
        ":aether_swift_compiler",
        "//common:aether_common",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

rust_test(
    name = "swift_golden_test",
    size = "medium",
    srcs = ["tests/swift_golden_test.rs"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/swiftui:swiftui_sources",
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
        ":aether_swift_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

alias(
    name = "swiftui_golden_test",
    actual = ":swift_golden_test",
)

py_test(
    name = "verify_swift_parity_test",
    size = "medium",
    srcs = ["tests/verify_swift_parity.py"],
    data = [
        "testdata/render_parity_ratchet.json",
        ":swift_compiler",
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux:dist",
        "//apps/aetherux/src/swiftui:swiftui_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    main = "tests/verify_swift_parity.py",
    type_checking = True,
    deps = [
        "//compilers/tests:ui_parity",
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

filegroup(
    name = "oss_sources",
    srcs = glob(
        [
            "docs/**",
            "lib/*.swift",
            "src/**/*.rs",
            "testdata/**/*",
            "tests/*.py",
            "tests/*.rs",
            "tools/*.rs",
        ],
        allow_empty = True,
    ) + [
        "AGENTS.md",
        "BUILD",
        "README.md",
        "defs.bzl",
    ],
)

exports_files([
    "BUILD",
    "README.md",
    "lib/AetherSwiftDSL.swift",
    "testdata/typecheck/ScreenMetadata.swift",
])

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob([
        "lib/**/*.swift",
        "src/**/*.rs",
    ]),
)
