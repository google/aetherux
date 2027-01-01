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

# iOS-specific compile targets for the core engine Swift wrapper (without WASM)

load("//:defs.bzl", "aether_combined_static_lib")
load("//build_defs:apple.bzl", "swift_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:core_library.bzl", "rust_core_static_library")
load("//build_defs:rust.bzl", "rust_library")
load("//build_defs:uniffi.bzl", "uniffi_swift_bindings")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["BUILD"])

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

# Production source files shared by both iOS crate flavours (`core/BUILD`).
_IOS_CORE_PROD_SRCS = [
    "//core:core_c_abi_srcs",
    "//core:core_common_srcs",
]

# `aether-client-core_test` in `client/core/android/BUILD` compiles
# `:aether_client_core_shared` with `--test`, so `#[cfg(test)]` modules stay in
# its source list (`rustc` skips them in non-test builds).
_IOS_CORE_SRCS = _IOS_CORE_PROD_SRCS + [
    "//core:core_c_abi_test_srcs",
    "//core:core_common_test_srcs",
]

_IOS_CORE_RUSTC_FLAGS = [
    "-Cstrip=symbols",
]

_IOS_CORE_COMPILE_DATA = [
    ":uniffi_manifest_stub",
    "//core:src/c_node_accessors.rs",
    "//core:src/node_shallow_copy.rs",
]

_IOS_CORE_RUSTC_ENV = {
    "CARGO_MANIFEST_DIR": "$(GENDIR)/" + project_path("client/core/ios/uniffi_manifest"),
    "C_NODE_ACCESSORS_RS": "$(execpath //core:src/c_node_accessors.rs)",
    "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
}

_IOS_CORE_DEPS = [
    "//deps/rust:uniffi",
    "//common:aether_common",
    "//core:aether_build_version",
    "//core/layout_solver:aether_layout_solver",
    "//core/lazy_scroll:aether_lazy_scroll",
    "//core/render_flags:aether_render_flags",
    "//protocol:aether_literal_json",
    "//protocol:layout_rust_proto",
    "//protocol:repository_bundle_rust_proto",
    "//protocol/style_kv:aether_style_kv",
    "//protocol:expr_rust_proto",
    "//protocol:protobuf",
    "//deps/rust:arc-swap",
    "//deps/rust:crossbeam-queue",
    "//deps/rust:lazy_static",
    "//deps/rust:libc",
    "//deps/rust:log",
    "//deps/rust:regex-lite",
    "//deps/rust:rustybuzz",
    "//deps/rust:serde",
    "//deps/rust:serde_json",
    "//deps/rust:unicode-properties",
    "//deps/rust:unicode-bidi",
    "//deps/rust:unicode-segmentation",
]

rust_library(
    name = "aether_client_core_shared",
    srcs = _IOS_CORE_SRCS,
    compile_data = _IOS_CORE_COMPILE_DATA,
    crate_features = [
        "boa_scripting",
        "uniffi_bindings",
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    rustc_env = _IOS_CORE_RUSTC_ENV,
    rustc_flags = _IOS_CORE_RUSTC_FLAGS,
    deps = _IOS_CORE_DEPS + [
        "//deps/rust:boa_engine",
    ],
)

# Lean iOS library (zero-scripting build)
rust_library(
    name = "aether_client_core_shared_lean",
    srcs = _IOS_CORE_PROD_SRCS,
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
    rustc_env = _IOS_CORE_RUSTC_ENV | {
        "CARGO_MANIFEST_DIR": "$(GENDIR)/" + project_path("client/core/ios/uniffi_manifest_lean"),
    },
    rustc_flags = _IOS_CORE_RUSTC_FLAGS,
    deps = _IOS_CORE_DEPS,
)

rust_core_static_library(
    name = "aether_client_core_optimized",
    library = ":aether_client_core_shared",
    visibility = ["//visibility:private"],
)

aether_combined_static_lib(
    name = "aether_client_core_archive",
    out = "libaether_client_core_shared.a",
    dep = ":aether_client_core_optimized",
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
        "swift.opt_uses_osize",
    ],
    module_name = "aether_client_core_shared",
    tags = ["manual"],
    deps = [
        ":aether_client_core_shared",
        "//deps/apple:Foundation",
        "//deps/apple:_Builtin_stdbool",
        "//deps/apple:_Builtin_stddef",
        "//deps/apple:_Builtin_stdint",
        "//deps/apple:swift_foundation",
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
        "swift.opt_uses_osize",
    ],
    module_name = "aether_client_core_shared",
    tags = ["manual"],
    deps = [
        ":aether_client_core_shared_lean",
        "//deps/apple:Foundation",
        "//deps/apple:_Builtin_stdbool",
        "//deps/apple:_Builtin_stddef",
        "//deps/apple:_Builtin_stdint",
        "//deps/apple:swift_foundation",
    ],
)
