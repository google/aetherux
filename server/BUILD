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

load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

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
        "//deps/rust:async-trait",
    ],
    deps = [
        "//common:aether_common",
        "//deps/rust:aes-gcm",
        "//deps/rust:base64",
        "//deps/rust:p256",
        "//deps/rust:rand",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:sha2",
        "//deps/rust:tokio",
        "//deps/rust:ureq",
    ],
)

rust_test(
    name = "aether_push_test",
    crate = ":aether_push",
    edition = "2021",
    proc_macro_deps = [
        "//deps/rust:async-trait",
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
        "//deps/rust:async-trait",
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
        "//deps/proto:upb_rust_sys",
        "//deps/rust:axum",
        "//deps/rust:base64",
        "//deps/rust:brotli",
        "//deps/rust:brotli-decompressor",
        "//deps/rust:flate2",
        "//deps/rust:hyper",
        "//deps/rust:hyper-util",
        "//deps/rust:icu_locale",
        "//deps/rust:percent-encoding",
        "//deps/rust:pulldown-cmark",
        "//deps/rust:rand_v0_8",
        "//deps/rust:regex",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:sha2_v0_10",
        "//deps/rust:tokio",
        "//deps/rust:tokio-stream",
        "//deps/rust:tower",
        "//deps/rust:ureq",
        "//native_views:aether_native_view_aot_registry",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_literal_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/wire:aether_wire",
        "//server/studio:aether_studio_assets",
        "//tools:aether_render_lib",
    ] + select({
        "//build_defs:macos": [],
        "//conditions:default": [
            "//deps/rust:notify",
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
        "//deps/rust:hyper-util",
        "//deps/rust:serde_json",
        "//deps/rust:tokio",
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
        "//deps/rust:async-trait",
    ],
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
