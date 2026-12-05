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

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "include/d3_live.h",
    "src/lib.rs",
])

filegroup(
    name = "srcs",
    srcs = glob(["src/**/*.rs"]),
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

rust_library(
    name = "d3_live_ffi",
    srcs = glob(["src/**/*.rs"]),
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/chart-ai:chart_live_ai",
        "//chart_live/crates/d3-live:d3_live",
        "//deps/rust:serde_json",
    ],
)

rust_library(
    name = "d3_live_ffi_jni",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["jni"],
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/chart-ai:chart_live_ai",
        "//chart_live/crates/d3-live:d3_live",
        "//deps/rust:jni",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "d3_live_ffi_test",
    size = "small",
    crate = ":d3_live_ffi",
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
)

rust_test(
    name = "d3_live_ffi_jni_test",
    size = "small",
    crate = ":d3_live_ffi_jni",
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
)

rust_shared_library(
    name = "d3_live_jni",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["jni"],
    edition = "2021",
    malloc = "//deps/platform:system_malloc",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/chart-ai:chart_live_ai",
        "//chart_live/crates/d3-live:d3_live",
        "//deps/rust:jni",
        "//deps/rust:serde_json",
    ],
)

objc_library(
    name = "d3_live_ffi_c",
    hdrs = ["include/d3_live.h"],
    tags = ["manual"],
    deps = [":d3_live_ffi"],
)
