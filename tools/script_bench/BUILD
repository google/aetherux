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

# Measures what package script engines cost in Boa: the numbers that set the per-module limits,
# the script thread's stack size and the order of the core's 2D kernels
# (docs/package_script_benchmarks.md). Never a dependency of an app.

load(
    "//native_views:three-live/engine.bzl",
    "THREE_LIVE_AUTHOR_ENGINE_ASSET",
    "THREE_LIVE_COMPILER_LIB",
)
load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_rust//rust:defs.bzl", "rust_shared_library")
load("//tools/build_defs/android:rules.bzl", "android_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//:__subpackages__"],
)

_DEPS = [
    THREE_LIVE_COMPILER_LIB,
    THREE_LIVE_AUTHOR_ENGINE_ASSET,
    "@crate_index//:boa_engine",
    "@crate_index//:serde_json",
]

rust_library(
    name = "aether_script_bench",
    srcs = [
        "src/lib.rs",
        "src/stack.rs",
        "src/workloads.rs",
    ],
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = _DEPS,
)

# Host run: `bazel run -c opt //tools/script_bench`.
# On a Pixel 8: `//aether_evals/benchmarks/android:aether_android_script_benchmark_test`.
rust_binary(
    name = "script_bench",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [":aether_script_bench"],
)

rust_test(
    name = "aether_script_bench_test",
    size = "medium",
    crate = ":aether_script_bench",
    edition = "2021",
)

# `com.google.aetherux.devtools.ScriptBench` for device benchmarks
# (aether_evals/benchmarks/android). Its own library, so the other device benchmarks' APKs do not
# carry Boa and three-live twice.
rust_shared_library(
    name = "aether_script_bench_jni",
    srcs = ["src/jni.rs"],
    edition = "2021",
    # A JVM loads this next to other Rust libraries; each linking its own tcmalloc corrupts frees.
    malloc = "//base:system_malloc",
    rustc_flags = [
        "-Copt-level=3",
        "-Clink-arg=-Wl,-z,max-page-size=16384",
    ],
    deps = [
        ":aether_script_bench",
        "@crate_index//:jni",
    ],
)

cc_library(
    name = "aether_script_bench_jni_cc",
    srcs = [":aether_script_bench_jni"],
    alwayslink = 1,
)

android_library(
    name = "aether_script_bench_android",
    testonly = True,
    srcs = ["android/com/google/aetherux/devtools/ScriptBench.kt"],
    # Depend on `:aether_script_bench_jni_cc` too, so the APK packages the library.
)
