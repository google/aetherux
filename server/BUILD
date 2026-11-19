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

# High-Performance, Unified AetherUX serving platform and developer JIT gateway

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "compiler_helper",
    srcs = ["src/compiler_helper.js"],
)

rust_library(
    name = "aether_push",
    srcs = ["src/push.rs"],
    crate_root = "src/push.rs",
    edition = "2021",
    proc_macro_deps = [
        "@crate_index//:async_trait",
    ],
    deps = [
        "//common:aether_common",
        "@crate_index//:aes_gcm",
        "@crate_index//:base64",
        "@crate_index//:p256",
        "@crate_index//:rand",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
        "@crate_index//:sha2",
        "@crate_index//:tokio",
        "@crate_index//:ureq",
    ],
)

rust_test(
    name = "aether_push_test",
    crate = ":aether_push",
    edition = "2021",
    proc_macro_deps = [
        "@crate_index//:async_trait",
    ],
)

rust_library(
    name = "aether_server_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = [
            "src/main.rs",
            "src/push.rs",
        ],
    ),
    compile_data = [
        "//client/web/runtime:inlined_assets",
        "//server/studio:studio_assets",
        "//protocol:dictionary_files",
    ],
    crate_features = ["bazel"],
    crate_root = "src/lib.rs",
    data = [
        "//client/web/runtime:inlined_assets",
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
        "//protocol:dictionary_files",
        "//server/studio:studio_assets",
    ],
    edition = "2021",
    proc_macro_deps = [
        "@crate_index//:async_trait",
    ],
    deps = [
        ":aether_push",
        "//client/web/runtime:aether_web_assets",
        "//client/web/runtime/plan:aether_runtime_plan",
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//compilers/a2ui:aether_a2ui_compiler",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/md:aether_md_compiler",
        "//compilers/styles:aether_styles",
        "//compilers/swiftui:aether_swift_compiler",
        "//core:aether_host_resolver",
        "//protocol:aether_literal_json",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/wire:aether_wire",
        "//server/studio:aether_studio_assets",
        "//tools:aether_render_lib",
        "@crate_index//:axum",
        "@crate_index//:base64",
        "@crate_index//:brotli",
        "@crate_index//:brotli_decompressor",
        "@crate_index//:flate2",
        "@crate_index//:hyper",
        "@crate_index//:hyper_util",
        "@crate_index//:icu_locale",
        "@crate_index//:percent_encoding",
        "@crate_index//:pulldown_cmark",
        "@crate_index//:rand",
        "@crate_index//:regex",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
        "@crate_index//:sha2",
        "@crate_index//:tokio",
        "@crate_index//:tokio_stream",
        "@crate_index//:tower",
        "@crate_index//:ureq",
        "//third_party/upb/rust/sys",
    ] + select({
        "@platforms//os:macos": [],
        "//conditions:default": [
            "@crate_index//:notify",
        ],
    }),
)

rust_binary(
    name = "aether_server",
    srcs = ["src/main.rs"],
    crate_features = ["bazel"],
    data = [
        "//client/web/runtime:inlined_assets",
        "//core:hermetic_test_fonts",
        "//protocol:dictionary_files",
        "//server/studio:studio_assets",
    ],
    edition = "2021",
    deps = [
        ":aether_server_lib",
        "@crate_index//:hyper_util",
        "@crate_index//:serde_json",
        "@crate_index//:tokio",
    ],
)

rust_test(
    name = "aether_server_unit_test",
    crate = ":aether_server_lib",
    crate_features = ["bazel"],
    data = [
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
    ],
    edition = "2021",
    proc_macro_deps = [
        "@crate_index//:async_trait",
    ],
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
