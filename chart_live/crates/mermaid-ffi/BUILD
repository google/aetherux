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

load("//build_defs:cc.bzl", "objc_library")
load("//build_defs:rust.bzl", "rust_library", "rust_shared_library", "rust_test")
load("//build_defs:wasm.bzl", "rust_wasm_module")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "include/mermaid_live.h",
    "src/lib.rs",
])

# The crate's sources, for the shared libraries the mobile packages build.
filegroup(
    name = "srcs",
    srcs = glob(["src/**/*.rs"]),
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# The C ABI (include/mermaid_live.h), also exported from the wasm32 build.
rust_library(
    name = "mermaid_live_ffi",
    srcs = glob(["src/**/*.rs"]),
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = ["//chart_live/crates/mermaid-live:mermaid_live"],
)

# The same plus the Android JNI entry points (`MermaidLiveNative`).
rust_library(
    name = "mermaid_live_ffi_jni",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["jni"],
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/mermaid-live:mermaid_live",
        "//deps/rust:jni",
    ],
)

rust_test(
    name = "mermaid_live_ffi_test",
    size = "small",
    crate = ":mermaid_live_ffi",
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
)

rust_test(
    name = "mermaid_live_ffi_jni_test",
    size = "small",
    crate = ":mermaid_live_ffi_jni",
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
)

# Shared JNI + C ABI library (`libmermaid_live_jni.so`) for Android / JVM callers.
rust_shared_library(
    name = "mermaid_live_jni",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["jni"],
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/mermaid-live:mermaid_live",
        "//deps/rust:jni",
    ],
)

# C header + Rust staticlib module for Swift / Objective-C callers.
objc_library(
    name = "mermaid_live_ffi_c",
    hdrs = ["include/mermaid_live.h"],
    module_name = "MermaidLiveC",
    tags = ["manual"],
    deps = [":mermaid_live_ffi"],
)

# WebAssembly SVG-only build (omits CL2D / AE2D encoders so LTO drops chart_live_scene).
rust_library(
    name = "mermaid_live_ffi_wasm",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["svg-only"],
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    tags = ["manual"],
    deps = ["//chart_live/crates/mermaid-live:mermaid_live"],
)

rust_wasm_module(
    name = "mermaid_live_wasm",
    srcs = glob(["src/**/*.rs"]),
    out = "mermaid_live.wasm",
    crate_features = ["svg-only"],
    edition = "2021",
    lib = ":mermaid_live_ffi_wasm",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    exports = [
        "_mermaid_live_alloc",
        "_mermaid_live_dealloc",
        "_mermaid_live_render",
        "_mermaid_live_result_data",
        "_mermaid_live_result_drawn",
        "_mermaid_live_result_free",
        "_mermaid_live_version",
    ],
    deps = ["//chart_live/crates/mermaid-live:mermaid_live"],
)
