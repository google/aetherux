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

filegroup(
    name = "llm_docs",
    srcs = [
        "docs/authoring_swiftui.md",
        "docs/llms-swiftui.txt",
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
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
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
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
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
        "AETHER_ROOT": "aether_ux",
        "AETHER_APP_ROOT": "apps/aetherux",
        "AETHER_JSX_GOLDEN_DIR": "compilers/jsx/testdata/golden",
        "AETHER_TEMPLATE_ROOT": "apps/templates/blank",
    },
    deps = [
        ":aether_swift_compiler",
        "//compilers/jsx:aether_compiler",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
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
    deps = [
        "//compilers/tests:ui_parity",
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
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
])
