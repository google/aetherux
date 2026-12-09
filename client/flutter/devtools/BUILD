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

# Test-only Aether style linker and fixture builder callable from Flutter/Dart
# unit and widget tests (`client/flutter/devtools`, the Flutter twin of
# `client/ios/devtools` and `client/android/devtools`). Never linked into apps.

load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:dart.bzl", "dart_library", "dart_native_asset", "dart_package")
load("//build_defs:rust.bzl", "rust_library", "rust_shared_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

dart_package(sound_null_safety = True)

exports_files(["src/lib.rs"])

filegroup(
    name = "oss_sources",
    srcs = [
        "hook/build.dart",
        "lib/aether_flutter_devtools.dart",
        "pubspec.yaml",
        "src/lib.rs",
    ],
)

rust_library(
    name = "aether_flutter_devtools_lib",
    testonly = True,
    srcs = ["src/lib.rs"],
    edition = "2021",
    deps = [
        "//compilers/styles:aether_styles",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether_flutter_devtools_test",
    size = "small",
    crate = ":aether_flutter_devtools_lib",
    edition = "2021",
)

# The fixture builder as a standalone shared library, for `flutter test` outside
# Bazel: `hook/build.dart` bundles `libaether_flutter_devtools_shared.so` (or
# `.dylib`) from `bazel-bin` as the package's native asset.
rust_shared_library(
    name = "aether_flutter_devtools_shared",
    testonly = True,
    srcs = ["src/lib.rs"],
    edition = "2021",
    deps = [
        "//compilers/styles:aether_styles",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

cc_library(
    name = "aether_flutter_devtools_native_lib",
    testonly = True,
    linkopts = select({
        "//build_defs:apple": ["-Wl,-all_load"],
        "//conditions:default": ["-Wl,--undefined-glob=c_aether_dev_*"],
    }),
    deps = [":aether_flutter_devtools_lib"],
    alwayslink = True,
)

dart_native_asset(
    name = "aether_flutter_devtools_asset",
    testonly = True,
    asset_id = "package:aether_flutter_devtools/aether_flutter_devtools",
    force_dynamic_link = True,
    deps = [":aether_flutter_devtools_native_lib"],
)

dart_library(
    name = "aether_flutter_devtools",
    testonly = True,
    srcs = ["lib/aether_flutter_devtools.dart"],
    native_assets = [":aether_flutter_devtools_asset"],
    required_libs = ["ffi"],
    deps = ["//deps/dart:ffi"],
)
