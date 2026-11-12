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

# Build-time Aether tooling callable from Android tests and benchmarks. Never a dependency of an
# app: `libaether_devtools.so` carries the style linker, which the shipped core does not.

load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_rust//rust:defs.bzl", "rust_shared_library", "rust_test")
load("//tools/build_defs/android:rules.bzl", "android_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

rust_shared_library(
    name = "aether_devtools",
    srcs = ["src/lib.rs"],
    edition = "2021",
    # Like the core library: a JVM loads both, and each linking its own tcmalloc corrupts frees.
    malloc = "//base:system_malloc",
    rustc_flags = [
        "-Copt-level=3",
        "-Clink-arg=-Wl,-z,max-page-size=16384",
    ],
    deps = [
        "//compilers/styles:aether_styles",
        "@crate_index//:jni",
    ],
)

# `crate = ":aether_devtools"` is not possible (a `rust_shared_library` provides no CrateInfo),
# so the source is listed.
rust_test(
    name = "aether_devtools_test",
    size = "small",
    srcs = ["src/lib.rs"],
    edition = "2021",
    deps = [
        "//compilers/styles:aether_styles",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "@crate_index//:jni",
    ],
)

cc_library(
    name = "aether_devtools_cc",
    srcs = [":aether_devtools"],
    alwayslink = 1,
)

# `com.google.aetherux.devtools.DevLinker`. Also depend on `:aether_devtools_cc` so the APK
# packages `libaether_devtools.so`.
android_library(
    name = "aether_devtools_android",
    srcs = ["src/com/google/aetherux/devtools/DevLinker.kt"],
    deps = [
        "//client/android/compose:aether_client_android_sdk",
    ],
)
