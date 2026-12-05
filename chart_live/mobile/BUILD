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

load("//build_defs:android.bzl", "android_library", "android_local_test")
load("//build_defs:apple.bzl", "ios_build_test", "ios_unit_test", "swift_library")
load("//build_defs:cc.bzl", "cc_library", "objc_library")
load("//build_defs:rust.bzl", "rust_shared_library")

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
        "//deps/rust:jni",
    ],
)

# Puts the shared library on the JVM tests' `java.library.path`.
cc_library(
    name = "mermaid_live_ffi_cc",
    srcs = [":mermaid_live_ffi"],
    alwayslink = 1,
)

# `libd3_live_ffi.so`: standalone C ABI + JNI entry points (`D3LiveNative`).
rust_shared_library(
    name = "d3_live_ffi",
    srcs = ["//chart_live/crates/d3-ffi:srcs"],
    crate_features = ["jni"],
    crate_root = "//chart_live/crates/d3-ffi:src/lib.rs",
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

cc_library(
    name = "d3_live_ffi_cc",
    srcs = [":d3_live_ffi"],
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
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_geometry",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:kotlinx_coroutines_jvm",
    ],
)

# The Compose sample (examples/android_compose), compiled so it stays in sync.
android_library(
    name = "chartlive_compose_sample",
    srcs = ["examples/android_compose/src/main/kotlin/com/google/chartlive/example/MermaidLiveSample.kt"],
    deps = [
        ":chartlive_compose",
        ":chartlive_core_android",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:kotlinx_coroutines_jvm",
    ],
)

android_library(
    name = "chartlive_core_test_lib",
    testonly = True,
    srcs = glob(["android/core/src/test/kotlin/**/*.kt"]),
    deps = [
        ":chartlive_core_android",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
    ],
)

# Plain JUnit (no Robolectric) against the host build of the native library.
android_local_test(
    name = "mermaid_live_jvm_test",
    size = "small",
    data = [":mermaid_live_ffi"],
    jvm_flags = ["-Djava.library.path=" + package_name()],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.MermaidLiveTest",
    deps = [
        ":chartlive_core_test_lib",
        ":mermaid_live_ffi_cc",
    ],
)

android_local_test(
    name = "d3_live_jvm_test",
    size = "small",
    data = [":d3_live_ffi"],
    jvm_flags = ["-Djava.library.path=" + package_name()],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.D3LiveTest",
    deps = [
        ":chartlive_core_test_lib",
        ":d3_live_ffi_cc",
    ],
)

android_library(
    name = "chartlive_compose_test_lib",
    testonly = True,
    srcs = glob(["android/compose/src/test/kotlin/**/*.kt"]),
    deps = [
        ":chartlive_compose",
        ":chartlive_core_android",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_geometry",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_test_core",
        "//deps/java:junit",
        "//deps/java:robolectric",
    ],
)

android_local_test(
    name = "mermaid_live_compose_test",
    size = "medium",
    data = [":mermaid_live_ffi"],
    jvm_flags = [
        "-Djava.library.path=" + package_name(),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.compose.MermaidLiveComposeTest",
    deps = [
        ":chartlive_compose_test_lib",
        ":mermaid_live_ffi_cc",
    ],
)

android_local_test(
    name = "d3_live_compose_test",
    size = "medium",
    data = [":d3_live_ffi"],
    jvm_flags = [
        "-Djava.library.path=" + package_name(),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    manifest = "android/compose/src/test/AndroidManifest.xml",
    test_class = "com.google.chartlive.compose.D3LiveComposeTest",
    deps = [
        ":chartlive_compose_test_lib",
        ":d3_live_ffi_cc",
    ],
)

# iOS. Modules are named as SwiftPM names them (`module_name`).

objc_library(
    name = "MermaidLiveC",
    hdrs = ["//chart_live/crates/mermaid-ffi:include/mermaid_live.h"],
    module_name = "MermaidLiveC",
    tags = ["manual"],
    deps = ["//chart_live/crates/mermaid-ffi:mermaid_live_ffi"],
)

objc_library(
    name = "D3LiveC",
    hdrs = ["//chart_live/crates/d3-ffi:include/d3_live.h"],
    module_name = "D3LiveC",
    tags = ["manual"],
    deps = ["//chart_live/crates/d3-ffi:d3_live_ffi"],
)

swift_library(
    name = "ChartScene",
    srcs = glob(["ios/Sources/ChartScene/*.swift"]),
    module_name = "ChartScene",
    tags = ["manual"],
    deps = [
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
)

swift_library(
    name = "MermaidLive",
    srcs = glob(["ios/Sources/MermaidLive/*.swift"]),
    module_name = "MermaidLive",
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":MermaidLiveC",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
)

swift_library(
    name = "mermaid_live_ios_test_lib",
    testonly = True,
    srcs = glob(["ios/Tests/MermaidLiveTests/*.swift"]),
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":MermaidLive",
        "//deps/apple:Foundation",
        "//deps/apple:XCTest",
    ],
)

swift_library(
    name = "mermaid_live_ios_sample",
    srcs = ["examples/ios_swiftui/MermaidLiveSample.swift"],
    tags = ["manual"],
    deps = [
        ":MermaidLive",
        "//deps/apple:SwiftUI",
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
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [":mermaid_live_ios_test_lib"],
)

swift_library(
    name = "D3Live",
    srcs = glob(["ios/Sources/D3Live/*.swift"]),
    module_name = "D3Live",
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":D3LiveC",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
)

swift_library(
    name = "d3_live_ios_test_lib",
    testonly = True,
    srcs = glob(["ios/Tests/D3LiveTests/*.swift"]),
    tags = ["manual"],
    deps = [
        ":ChartScene",
        ":D3Live",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:XCTest",
    ],
)

ios_build_test(
    name = "d3_live_ios_build_test",
    minimum_os_version = "16.0",
    targets = [
        ":D3Live",
        ":d3_live_ios_test_lib",
    ],
)

ios_unit_test(
    name = "d3_live_ios_test",
    minimum_os_version = "16.0",
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [":d3_live_ios_test_lib"],
)
