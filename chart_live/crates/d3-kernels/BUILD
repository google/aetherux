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

exports_files(["include/d3_live_kernels.h"])

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# The d3-live kernels (Delaunay, contours, d3-force ticks) as a C ABI v1 kernel table, with no
# JS engine in it.
rust_library(
    name = "d3_live_kernels",
    srcs = glob(["src/**/*.rs"]),
    edition = "2021",
    deps = ["//chart_live/crates/chart-accel:chart_live_accel"],
)

# `libd3_live_kernels_shared.so`, loaded by Android hosts (`dlopen`).
rust_shared_library(
    name = "d3_live_kernels_shared",
    srcs = glob(["src/**/*.rs"]),
    edition = "2021",
    malloc = "//deps/platform:system_malloc",
    deps = ["//chart_live/crates/chart-accel:chart_live_accel"],
)

# The C header (`D3LiveKernelsC` Swift module) over the statically linked table, for iOS hosts.
objc_library(
    name = "D3LiveKernelsC",
    hdrs = ["include/d3_live_kernels.h"],
    includes = ["include"],
    module_name = "D3LiveKernelsC",
    tags = ["manual"],
    deps = [":d3_live_kernels"],
)

rust_test(
    name = "d3_live_kernels_test",
    size = "small",
    crate = ":d3_live_kernels",
    edition = "2021",
)
