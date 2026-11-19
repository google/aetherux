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

load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_cc//cc:objc_library.bzl", "objc_library")
load("@rules_rust//rust:defs.bzl", "rust_shared_library")
load("//tools/build_defs/android:rules.bzl", "android_library", "android_local_test")
load("//tools/build_defs/apple:ios.bzl", "ios_build_test", "ios_unit_test")
load("//tools/build_defs/swift:swift_library.bzl", "swift_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "oss_sources",
    srcs = glob(["**/*"]),
)

# `libmermaid_live_ffi.so`: the C ABI plus the JNI entry points `MermaidLiveNative` binds. Built
# for the host here (JVM tests); the AAR builds it per ABI (scripts/build_android_aar.sh).
rust_shared_library(
    name = "mermaid_live_ffi",
    srcs = ["//chart_live/crates/mermaid-ffi:srcs"],
    crate_features = ["jni"],
    crate_root = "//chart_live/crates/mermaid-ffi:src/lib.rs",
    edition = "2021",
    rustc_env = {"CARGO_PKG_VERSION": "0.1.0"},
    deps = [
        "//chart_live/crates/mermaid-live:mermaid_live",
        "@crate_index//:jni",
    ],
)

# Puts the shared library on the JVM tests' `java.library.path`.
cc_library(
    name = "mermaid_live_ffi_cc",
    srcs = [":mermaid_live_ffi"],
    alwayslink = 1,
)

# JNI bindings, the CL2D decoder, the report and the AI editor: plain Kotlin, no Android APIs.
android_library(
    name = "chartlive_core_android",
    srcs = glob(["android/core/src/main/kotlin/**/*.kt"]),
)

# Compose: `ChartSceneCanvas` and `MermaidLive`.
android_library(
    name = "chartlive_compose",
    srcs = glob(["android/compose/src/main/kotlin/**/*.kt"]),
    # A standalone library: it compiles on Dispatchers.Default, with no app-provided executors.
    disable_lint_checks = ["GlobalCoroutineDispatchers"],
    exports = [":chartlive_core_android"],
    deps = [
        ":chartlive_core_android",
        "//third_party/java/androidx/compose/foundation",
        "//third_party/java/androidx/compose/foundation/layout",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
        "//third_party/java/androidx/compose/ui/geometry",
        "//third_party/java/androidx/compose/ui/graphics",
        "//third_party/java/androidx/compose/ui/text",
        "//third_party/java/androidx/compose/ui/unit",
        "//third_party/kotlin/kotlinx_coroutines:kotlinx_coroutines-jvm",
    ],
)

# The Compose sample (examples/android_compose), compiled so it stays in sync.
android_library(
    name = "chartlive_compose_sample",
    srcs = ["examples/android_compose/src/main/kotlin/com/google/chartlive/example/MermaidLiveSample.kt"],
    deps = [
        ":chartlive_compose",
        ":chartlive_core_android",
        "//third_party/java/androidx/compose/foundation",
        "//third_party/java/androidx/compose/foundation/layout",
        "//third_party/java/androidx/compose/material3",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
        "//third_party/java/androidx/compose/ui/text",
        "//third_party/java/androidx/compose/ui/unit",
        "//third_party/kotlin/kotlinx_coroutines:kotlinx_coroutines-jvm",
    ],
)

android_library(
    name = "chartlive_core_test_lib",
    testonly = True,
    srcs = glob(["android/core/src/test/kotlin/**/*.kt"]),
    deps = [
        ":chartlive_core_android",
        "//third_party/java/junit:junit-android",
        "//third_party/kotlin/kotlinx_coroutines:kotlinx_coroutines-jvm",
    ],
)

# Plain JUnit (no Robolectric) against the host build of the native library.
android_local_test(
    name = "mermaid_live_jvm_test",
    size = "small",
    data = [":mermaid_live_ffi"],
    jvm_flags = ["-Djava.library.path=chart_live/mobile"],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.MermaidLiveTest",
    deps = [
        ":chartlive_core_test_lib",
        ":mermaid_live_ffi_cc",
    ],
)

android_library(
    name = "chartlive_compose_test_lib",
    testonly = True,
    srcs = glob(["android/compose/src/test/kotlin/**/*.kt"]),
    deps = [
        ":chartlive_compose",
        ":chartlive_core_android",
        "//third_party/android/androidx_test/core",
        "//third_party/java/androidx/compose/foundation/layout",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
        "//third_party/java/androidx/compose/ui/geometry",
        "//third_party/java/androidx/compose/ui/graphics",
        "//third_party/java/androidx/compose/ui/test",
        "//third_party/java/androidx/compose/ui/test_junit4",
        "//third_party/java/androidx/compose/ui/text",
        "//third_party/java/androidx/compose/ui/unit",
        "//third_party/java/junit:junit-android",
        "//third_party/java/robolectric",
    ],
)

android_local_test(
    name = "mermaid_live_compose_test",
    size = "medium",
    data = [":mermaid_live_ffi"],
    jvm_flags = [
        "-Djava.library.path=chart_live/mobile",
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.compose.MermaidLiveComposeTest",
    deps = [
        ":chartlive_compose_test_lib",
        ":mermaid_live_ffi_cc",
    ],
)

# iOS. Swift module names follow the declaring package, so modules are imported by short names
# through `-module-alias` (as SwiftPM names them).
_P = "aether_ux_chart_live_mobile_"

_ALIASES = [
    "-module-alias",
    "ChartScene=" + _P + "ChartScene",
    "-module-alias",
    "MermaidLiveC=" + _P + "MermaidLiveC",
    "-module-alias",
    "MermaidLive=" + _P + "MermaidLive",
]

objc_library(
    name = "MermaidLiveC",
    hdrs = ["//chart_live/crates/mermaid-ffi:include/mermaid_live.h"],
    tags = ["manual"],
    deps = ["//chart_live/crates/mermaid-ffi:mermaid_live_ffi"],
)

swift_library(
    name = "ChartScene",
    srcs = glob(["ios/Sources/ChartScene/*.swift"]),
    tags = ["manual"],
    deps = ["//third_party/apple_frameworks:Foundation"],
)

swift_library(
    name = "MermaidLive",
    srcs = glob(["ios/Sources/MermaidLive/*.swift"]),
    copts = _ALIASES,
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":MermaidLiveC",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:SwiftUI",
    ],
)

swift_library(
    name = "mermaid_live_ios_test_lib",
    testonly = True,
    srcs = glob(["ios/Tests/MermaidLiveTests/*.swift"]),
    copts = _ALIASES,
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":MermaidLive",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:XCTest",
    ],
)

swift_library(
    name = "mermaid_live_ios_sample",
    srcs = ["examples/ios_swiftui/MermaidLiveSample.swift"],
    copts = _ALIASES,
    tags = ["manual"],
    deps = [
        ":MermaidLive",
        "//third_party/apple_frameworks:SwiftUI",
    ],
)

ios_build_test(
    name = "mermaid_live_ios_build_test",
    minimum_os_version = "16.0",
    targets = [
        ":MermaidLive",
        ":mermaid_live_ios_sample",
        ":mermaid_live_ios_test_lib",
    ],
)

ios_unit_test(
    name = "mermaid_live_ios_test",
    minimum_os_version = "16.0",
    runner = "//testing/utp/ios:IOS_LATEST",
    tags = ["ios"],
    deps = [":mermaid_live_ios_test_lib"],
)
