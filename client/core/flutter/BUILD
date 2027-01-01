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

# Flutter-specific compile targets for the shared Rust core C-ABI + Dart DL wrapper.

load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:core_library.bzl", "rust_core_shared_library")
load("//build_defs:rust.bzl", "rust_library", "rust_shared_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "BUILD",
    "src/lib.rs",
])

filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "src/lib.rs",
    ],
)

_FLUTTER_CORE_SRCS = [
    "//core:core_c_abi_srcs",
    "//core:core_common_srcs",
]

_FLUTTER_CORE_COMPILE_DATA = [
    "//core:src/c_node_accessors.rs",
    "//core:src/node_shallow_copy.rs",
]

_FLUTTER_CORE_RUSTC_ENV = {
    "C_NODE_ACCESSORS_RS": "$(execpath //core:src/c_node_accessors.rs)",
    "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
}

genrule(
    name = "flutter_c_abi_lds",
    outs = ["flutter_c_abi.lds"],
    cmd = "printf '{ global: c_*; local: *; };\\n' > $@",
)

cc_library(
    name = "flutter_android_link_lib",
    additional_linker_inputs = select({
        "//build_defs:android": [":flutter_c_abi_lds"],
        "//conditions:default": [],
    }),
    linkopts = select({
        "//build_defs:android": [
            "-llog",
            "-Wl,--undefined-glob=c_*",
            "-Wl,--version-script=$(execpath :flutter_c_abi_lds)",
            "-Wl,--gc-sections",
            "-Wl,--icf=all",
            "-Wl,--no-eh-frame-hdr",
            "-Wl,--strip-all",
        ],
        "//conditions:default": [],
    }),
)

_FLUTTER_CORE_DEPS = [
    ":flutter_android_link_lib",
    "//common:aether_common",
    "//core:aether_build_version",
    "//core/layout_solver:aether_layout_solver",
    "//core/lazy_scroll:aether_lazy_scroll",
    "//core/render_flags:aether_render_flags",
    "//protocol:aether_literal_json",
    "//protocol:expr_rust_proto",
    "//protocol:layout_rust_proto",
    "//protocol:protobuf",
    "//protocol:repository_bundle_rust_proto",
    "//protocol/style_kv:aether_style_kv",
    "//deps/rust:arc-swap",
    "//deps/rust:crossbeam-queue",
    "//deps/rust:lazy_static",
    "//deps/rust:libc",
    "//deps/rust:log",
    "//deps/rust:regex-lite",
    "//deps/rust:rustybuzz",
    "//deps/rust:serde",
    "//deps/rust:serde_json",
    "//deps/rust:unicode-bidi",
    "//deps/rust:unicode-properties",
    "//deps/rust:unicode-segmentation",
]

_FLUTTER_SHARED_RUSTC_FLAGS = [
    "-Copt-level=3",
    "-Ccodegen-units=1",
    "-Cstrip=symbols",
] + select({
    "//build_defs:android": [
        "-Clink-arg=-llog",
        "-Clink-arg=-Wl,-z,max-page-size=16384",
        "-Clink-arg=-Wl,--gc-sections",
        "-Clink-arg=-Wl,--icf=all",
        "-Clink-arg=-Wl,--exclude-libs,ALL",
        "-Clink-arg=-Wl,--no-eh-frame-hdr",
        "-Clink-arg=-Wl,--strip-all",
        "-Cpanic=abort",
        "-Cforce-unwind-tables=no",
    ],
    "//conditions:default": [
        "-Cpanic=unwind",
    ],
})

rust_library(
    name = "aether_client_core_c_abi",
    srcs = _FLUTTER_CORE_SRCS,
    compile_data = _FLUTTER_CORE_COMPILE_DATA,
    crate_features = [
        "boa_scripting",
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    rustc_env = _FLUTTER_CORE_RUSTC_ENV,
    rustc_flags = _FLUTTER_SHARED_RUSTC_FLAGS,
    deps = _FLUTTER_CORE_DEPS + [
        "//deps/rust:boa_engine",
    ],
)

rust_library(
    name = "aether_client_core_c_abi_lean",
    srcs = _FLUTTER_CORE_SRCS,
    compile_data = _FLUTTER_CORE_COMPILE_DATA,
    crate_features = [
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    rustc_env = _FLUTTER_CORE_RUSTC_ENV,
    rustc_flags = _FLUTTER_SHARED_RUSTC_FLAGS,
    deps = _FLUTTER_CORE_DEPS,
)

rust_library(
    name = "aether_client_core_flutter_lib",
    srcs = ["src/lib.rs"],
    edition = "2021",
    deps = [":aether_client_core_c_abi"],
)

rust_library(
    name = "aether_client_core_flutter_lean_lib",
    srcs = ["src/lib.rs"],
    aliases = {":aether_client_core_c_abi_lean": "aether_client_core_c_abi"},
    edition = "2021",
    deps = [":aether_client_core_c_abi_lean"],
)

rust_core_shared_library(
    name = "aether_client_core_flutter",
    srcs = ["src/lib.rs"],
    edition = "2021",
    rustc_flags = _FLUTTER_SHARED_RUSTC_FLAGS,
    deps = [":aether_client_core_c_abi"],
)

rust_shared_library(
    name = "aether_client_core_flutter_lean",
    srcs = ["src/lib.rs"],
    aliases = {":aether_client_core_c_abi_lean": "aether_client_core_c_abi"},
    edition = "2021",
    rustc_flags = _FLUTTER_SHARED_RUSTC_FLAGS,
    deps = [":aether_client_core_c_abi_lean"],
)

rust_test(
    name = "aether_client_core_flutter_test",
    size = "small",
    crate = ":aether_client_core_flutter_lib",
    edition = "2021",
)
