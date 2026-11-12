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

# macOS-specific compile targets for the core engine Swift wrapper

load("//devtools/rust/uniffi:uniffi.bzl", "uniffi_swift_bindings")
load("//:defs.bzl", "aether_combined_static_lib")
load("@rules_rust//rust:defs.bzl", "rust_library")
load("//tools/build_defs/swift:swift_library.bzl", "swift_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# uniffi's proc macros read `CARGO_MANIFEST_DIR/Cargo.toml` at compile time
# for the crate name. Bazel has no Cargo, so a minimal stand-in manifest is
# generated into its own subdirectory (not next to the real `Cargo.toml`
# checked in here, which documents the crate for standalone Cargo builds).
genrule(
    name = "uniffi_manifest_stub",
    outs = ["uniffi_manifest/Cargo.toml"],
    cmd = "printf '[package]\\nname = \"aether_client_core_shared\"\\nversion = \"0.1.0\"\\n' > $@",
)

genrule(
    name = "uniffi_manifest_lean_stub",
    outs = ["uniffi_manifest_lean/Cargo.toml"],
    cmd = "printf '[package]\\nname = \"aether_client_core_shared_lean\"\\nversion = \"0.1.0\"\\n' > $@",
)

# Source files shared by both macOS crate flavours, defined once in `core/BUILD`.
_MACOS_CORE_SRCS = [
    "//core:core_c_abi_srcs",
    "//core:core_c_abi_test_srcs",
    "//core:core_common_srcs",
    "//core:core_common_test_srcs",
]

_MACOS_CORE_COMPILE_DATA = [
    ":uniffi_manifest_stub",
    "//core:src/c_node_accessors.rs",
    "//core:src/node_shallow_copy.rs",
]

_MACOS_CORE_RUSTC_ENV = {
    "CARGO_MANIFEST_DIR": "$(GENDIR)/client/core/macos/uniffi_manifest",
    "C_NODE_ACCESSORS_RS": "$(execpath //core:src/c_node_accessors.rs)",
    "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
}

_MACOS_CORE_DEPS = [
    "//devtools/rust/uniffi",
    "//common:aether_common",
    "//core:aether_build_version",
    "//core/layout_solver:aether_layout_solver",
    "//core/lazy_scroll:aether_lazy_scroll",
    "//core/render_flags:aether_render_flags",
    "//protocol:aether_literal_json",
    "@googleapis//google/api/expr/v1alpha1:expr_rust_proto",
    "//protocol:layout_rust_proto",
    "@protobuf//rust:protobuf",
    "//protocol:repository_bundle_rust_proto",
    "//protocol/style_kv:aether_style_kv",
    "@crate_index//:arc_swap",
    "@crate_index//:crossbeam_queue",
    "@crate_index//:lazy_static",
    "@crate_index//:libc",
    "@crate_index//:log",
    "@crate_index//:regex_lite",
    "@crate_index//:rustybuzz",
    "@crate_index//:serde",
    "@crate_index//:serde_json",
    "@crate_index//:unicode_bidi",
    "@crate_index//:unicode_properties",
    "@crate_index//:unicode_segmentation",
]

rust_library(
    name = "aether_client_core_shared",
    srcs = _MACOS_CORE_SRCS,
    compile_data = _MACOS_CORE_COMPILE_DATA,
    crate_features = [
        "boa_scripting",
        "uniffi_bindings",
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    rustc_env = _MACOS_CORE_RUSTC_ENV,
    deps = _MACOS_CORE_DEPS + [
        "@crate_index//:boa_engine",
    ],
)

# Lean macOS library (zero-scripting build)
rust_library(
    name = "aether_client_core_shared_lean",
    srcs = _MACOS_CORE_SRCS,
    compile_data = [
        ":uniffi_manifest_lean_stub",
        "//core:src/c_node_accessors.rs",
        "//core:src/node_shallow_copy.rs",
    ],
    crate_features = [
        "uniffi_bindings",
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    rustc_env = _MACOS_CORE_RUSTC_ENV | {
        "CARGO_MANIFEST_DIR": "$(GENDIR)/client/core/macos/uniffi_manifest_lean",
    },
    deps = _MACOS_CORE_DEPS,
)

aether_combined_static_lib(
    name = "aether_client_core_archive",
    out = "libaether_client_core_shared.a",
    dep = ":aether_client_core_shared",
)

aether_combined_static_lib(
    name = "aether_client_core_archive_lean",
    out = "libaether_client_core_shared_lean.a",
    dep = ":aether_client_core_shared_lean",
)

uniffi_swift_bindings(
    name = "aether_client_swift_bindings",
    lib_name = "aether_client_core_shared",
    library = ":aether_client_core_shared",
    module_name = "aether_client_core_sharedFFI",
)

swift_library(
    name = "aether_client_core_swift_lib",
    srcs = [":aether_client_swift_bindings"],
    features = [
        "-swift.layering_check",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_core_shared",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:_Builtin_stdbool",
        "//third_party/apple_frameworks:_Builtin_stddef",
        "//third_party/apple_frameworks:_Builtin_stdint",
        "//third_party/swift/foundation",
    ],
)

uniffi_swift_bindings(
    name = "aether_client_swift_bindings_lean",
    lib_name = "aether_client_core_shared",
    library = ":aether_client_core_shared_lean",
    module_name = "aether_client_core_sharedFFI",
)

swift_library(
    name = "aether_client_core_swift_lib_lean",
    srcs = [":aether_client_swift_bindings_lean"],
    features = [
        "-swift.layering_check",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_core_shared_lean",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:_Builtin_stdbool",
        "//third_party/apple_frameworks:_Builtin_stddef",
        "//third_party/apple_frameworks:_Builtin_stdint",
        "//third_party/swift/foundation",
    ],
)
