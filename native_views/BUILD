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
load("@rules_python//python:defs.bzl", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_test")
load("//tools/build_defs/android:rules.bzl", "android_library", "android_local_test")
load(":defs.bzl", "aether_native_view")
load(
    ":mermaid-live/engine.bzl",
    "MERMAID_LIVE_IOS_C",
    "MERMAID_LIVE_IOS_C_MODULE",
    "MERMAID_LIVE_JNI_SHARED",
    "MERMAID_LIVE_WASM",
)
load(
    ":three-live/engine.bzl",
    "THREE_LIVE_ANDROID_KERNELS",
    "THREE_LIVE_ANDROID_RUNTIME",
    "THREE_LIVE_COMPILER_BUNDLE",
    "THREE_LIVE_COMPILER_LIB",
    "THREE_LIVE_ENGINE_REQUIREMENTS",
    "THREE_LIVE_IOS_KERNELS",
    "THREE_LIVE_IOS_KERNELS_C_MODULE",
    "THREE_LIVE_IOS_KERNELS_MODULE",
    "THREE_LIVE_IOS_RUNTIME",
    "THREE_LIVE_IOS_RUNTIME_MODULE",
    "THREE_LIVE_KERNELS_LIB",
    "THREE_LIVE_KERNELS_SHARED",
    "THREE_LIVE_WEB",
    "XR_LIVE_WEB",
)

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# First-party native view packages (native_views/README.md). Each package
# directory holds an aether_native_view.json manifest and its platform sources.
filegroup(
    name = "packages",
    srcs = glob(
        ["**"],
        exclude = [
            "BUILD",
            "**/node_modules/**",
            "tests/**",
        ],
    ),
)

# Just the manifests: what a compiler reads to type a native view's props
# (`native_view_schema` in client/web/ssr/src/native_views.rs).
filegroup(
    name = "manifests",
    srcs = glob(["*/aether_native_view.json"]),
)

exports_files([
    "README.md",
    "aether_native_view.schema.json",
    "mermaid-live/engine.bzl",
    "three-live/engine.bzl",
])

# `@aether/lottie`. The web player (lottie-web light) is staged from
# //third_party/javascript/lottie by the build (manifest `web.vendor`).
aether_native_view(
    name = "lottie",
    android_deps = [
        "//third_party/java/android_libs/lottie",
        "//third_party/java/android_libs/lottie:lottie_compose",
        "//third_party/java/androidx/compose/foundation",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
    ],
    android_srcs = ["lottie/android/LottieView.kt"],
    ios_deps = [
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/swift/Lottie",
    ],
    ios_module_aliases = {"Lottie": "third_party_swift_Lottie_Lottie"},
    ios_srcs = ["lottie/ios/LottieView.swift"],
    package_dir = "lottie",
)

# `@aether/maps` and `@aether/three-live`: Maps SDK on Android and Filament /
# RealityKit scene runtimes for ThreeLive are built through Gradle / SPM from
# the manifest, while `@aether/maps` on iOS uses system MapKit in google3.
aether_native_view(
    name = "maps",
    ios_deps = [
        "//third_party/apple_frameworks:MapKit",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UIKit",
    ],
    ios_srcs = ["maps/ios/NativeMapView.swift"],
    package_dir = "maps",
)

# Stages the hosted `ThreeEngine` bundle and its Aether v1 host bridge/init
# scripts for Bazel Android/iOS builds (`aether_three_live/...`).
genrule(
    name = "three_live_hosted_assets",
    srcs = [
        "three-live/js/three_live_host_bridge.js",
        THREE_LIVE_COMPILER_BUNDLE,
        "three-live/js/three_live_host_init.js",
    ],
    outs = [
        "three_live_hosted_assets/aether_three_live/three_live_host_bridge.js",
        "three_live_hosted_assets/aether_three_live/three-live-compiler-bundle.min.js",
        "three_live_hosted_assets/aether_three_live/three_live_host_init.js",
    ],
    cmd = """
mkdir -p $(@D)/three_live_hosted_assets/aether_three_live
cp $(execpath three-live/js/three_live_host_bridge.js) $(execpath three_live_hosted_assets/aether_three_live/three_live_host_bridge.js)
cp $(execpath """ + THREE_LIVE_COMPILER_BUNDLE + """) $(execpath three_live_hosted_assets/aether_three_live/three-live-compiler-bundle.min.js)
cp $(execpath three-live/js/three_live_host_init.js) $(execpath three_live_hosted_assets/aether_three_live/three_live_host_init.js)
""",
)

# Boa-free C-ABI v1 native geometry, CSG, texture, PNG, CRC-32, and USDZ
# accelerators packaged for Android JNI / `dlopen`.
cc_library(
    name = "three_live_kernels_shared_cc",
    srcs = [THREE_LIVE_KERNELS_SHARED],
    alwayslink = 1,
)

aether_native_view(
    name = "three_live",
    package_name = "@aether/three-live",
    android_assets = [":three_live_hosted_assets"],
    android_assets_dir = "three_live_hosted_assets",
    android_deps = [
        ":three_live_kernels_shared_cc",
        THREE_LIVE_ANDROID_KERNELS,
        THREE_LIVE_ANDROID_RUNTIME,
        "//third_party/java/androidx/compose/foundation",
        "//third_party/java/androidx/compose/foundation/layout",
        "//third_party/java/androidx/compose/material",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
        "//third_party/java/androidx/compose/ui/graphics",
        "//third_party/java/androidx/compose/ui/text",
        "//third_party/java/androidx/compose/ui/unit",
        "//third_party/java/androidx/lifecycle/common",
        "//third_party/kotlin/kotlinx_coroutines",
    ],
    android_manifest = "three-live/android/AndroidManifest.xml",
    android_srcs = [
        "three-live/android/ThreeLiveHostedBackend.kt",
        "three-live/android/ThreeLiveView.kt",
    ],
    ios_data = [":three_live_hosted_assets"],
    ios_deps = [
        THREE_LIVE_IOS_KERNELS,
        THREE_LIVE_IOS_RUNTIME,
        "//third_party/apple_frameworks:Combine",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:RealityKit",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UIKit",
    ],
    ios_module_aliases = {
        "ThreeLiveKernels": THREE_LIVE_IOS_KERNELS_MODULE,
        "ThreeLiveKernelsC": THREE_LIVE_IOS_KERNELS_C_MODULE,
        "ThreeLiveRuntime": THREE_LIVE_IOS_RUNTIME_MODULE,
    },
    ios_srcs = [
        "three-live/ios/ThreeLiveHostedBackend.swift",
        "three-live/ios/ThreeLiveView.swift",
    ],
    package_dir = "three-live",
    web_vendor = {
        "three-live-compiler-bundle.min.js": THREE_LIVE_COMPILER_BUNDLE,
        "three-live-full.js": THREE_LIVE_WEB,
        "xr-live-full.js": XR_LIVE_WEB,
    },
)

# `@aether/media-player`: Media3 / ExoPlayer on Android is built through Gradle
# from the manifest (`android.maven`), while iOS uses system AVFoundation / AVKit
# in google3.
aether_native_view(
    name = "media_player",
    ios_deps = [
        "//third_party/apple_frameworks:AVFoundation",
        "//third_party/apple_frameworks:AVKit",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UIKit",
    ],
    ios_srcs = ["media-player/ios/MediaPlayerView.swift"],
    package_dir = "media-player",
)

cc_library(
    name = "mermaid_live_jni_cc",
    srcs = [MERMAID_LIVE_JNI_SHARED],
    alwayslink = 1,
)

# `@aether/mermaid-live`: tier-3 client view over Mermaid-Live (`AE2D` on Android
# and iOS through `Ae2dCanvasPlayer`; sandboxed Wasm iframe on Web).
aether_native_view(
    name = "mermaid_live",
    package_name = "@aether/mermaid-live",
    android_deps = [
        ":mermaid_live_jni_cc",
        "//third_party/java/androidx/compose/foundation",
        "//third_party/java/androidx/compose/foundation/layout",
        "//third_party/java/androidx/compose/runtime",
        "//third_party/java/androidx/compose/ui",
        "//third_party/java/androidx/compose/ui/geometry",
        "//third_party/java/androidx/compose/ui/graphics",
        "//third_party/java/androidx/compose/ui/text",
        "//third_party/java/androidx/compose/ui/unit",
    ],
    android_manifest = "mermaid-live/android/AndroidManifest.xml",
    android_srcs = [
        "mermaid-live/android/MermaidLiveFfi.kt",
        "mermaid-live/android/MermaidLiveView.kt",
    ],
    ios_deps = [
        MERMAID_LIVE_IOS_C,
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:SwiftUI",
    ],
    ios_module_aliases = {
        "MermaidLiveC": MERMAID_LIVE_IOS_C_MODULE,
    },
    ios_srcs = [
        "mermaid-live/ios/MermaidLiveView.swift",
    ],
    package_dir = "mermaid-live",
    web_vendor = {
        "mermaid_live.wasm": MERMAID_LIVE_WASM,
    },
)

# ---------------------------------------------------------------------------
# P4 Verification Suites: Hosted Corpus Parity, Android JNI Backend, One-Boa
# ---------------------------------------------------------------------------

rust_test(
    name = "three_live_hosted_parity_test",
    size = "medium",
    srcs = ["tests/three_live_hosted_parity_test.rs"],
    compile_data = [
        "three-live/js/three_live_host_bridge.js",
        "three-live/js/three_live_host_init.js",
        THREE_LIVE_COMPILER_BUNDLE,
        THREE_LIVE_ENGINE_REQUIREMENTS,
    ],
    edition = "2021",
    rustc_env = {
        "THREE_LIVE_BRIDGE_JS": "$(execpath three-live/js/three_live_host_bridge.js)",
        "THREE_LIVE_BUNDLE_JS": "$(execpath " + THREE_LIVE_COMPILER_BUNDLE + ")",
        "THREE_LIVE_INIT_JS": "$(execpath three-live/js/three_live_host_init.js)",
        "THREE_LIVE_REQUIREMENTS_JSON": "$(execpath " + THREE_LIVE_ENGINE_REQUIREMENTS + ")",
    },
    deps = [
        THREE_LIVE_COMPILER_LIB,
        "//client/core/ios:aether_client_core_shared",
        "@crate_index//:serde_json",
    ],
)

genrule(
    name = "stage_three_live_test_jni_libs",
    testonly = True,
    srcs = [
        "//client/core/android:aether_client_core_shared",
        THREE_LIVE_KERNELS_LIB,
        THREE_LIVE_KERNELS_SHARED,
    ],
    outs = [
        "test_jni/libaether_client_core_shared.so",
        "test_jni/libthree_live_kernels.rlib",
        "test_jni/libthree_live_kernels.so",
    ],
    cmd = """
mkdir -p $(@D)/test_jni
cp $(execpath //client/core/android:aether_client_core_shared) $(execpath test_jni/libaether_client_core_shared.so)
cp $(execpath """ + THREE_LIVE_KERNELS_LIB + """) $(execpath test_jni/libthree_live_kernels.rlib)
cp $(execpath """ + THREE_LIVE_KERNELS_SHARED + """) $(execpath test_jni/libthree_live_kernels.so)
""",
)

android_library(
    name = "three_live_hosted_backend_test_lib",
    testonly = True,
    srcs = ["tests/ThreeLiveHostedBackendTest.kt"],
    manifest = "tests/AndroidManifest.xml",
    deps = [
        ":three_live_android",
        THREE_LIVE_ANDROID_KERNELS,
        THREE_LIVE_ANDROID_RUNTIME,
        "//client/android/compose:aether_client_android_sdk",
        "//protocol/wire:upb_kotlin_proto",
        "//third_party/java/junit:junit-android",
        "//third_party/java/robolectric",
        "//third_party/java/truth:truth-android",
        "//third_party/kotlin/kotlinx_coroutines",
    ],
)

android_local_test(
    name = "three_live_hosted_backend_android_test",
    size = "medium",
    data = [
        ":stage_three_live_test_jni_libs",
    ],
    env = {
        "LD_LIBRARY_PATH": "native_views/test_jni",
    },
    jvm_flags = [
        "-Djava.library.path=native_views/test_jni",
    ],
    manifest = "tests/AndroidManifest.xml",
    test_class = "com.google.aetherux.views.threelive.ThreeLiveHostedBackendTest",
    deps = [
        ":three_live_hosted_backend_test_lib",
        ":three_live_kernels_shared_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

genquery(
    name = "three_live_android_deps_query",
    testonly = True,
    expression = "deps(//native_views:three_live_android)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":three_live_android"],
)

genquery(
    name = "three_live_ios_deps_query",
    testonly = True,
    expression = "deps(//native_views:three_live_ios)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":three_live_ios"],
)

genquery(
    name = "aether_core_android_deps_query",
    testonly = True,
    expression = "deps(//client/core/android:aether_client_core_shared)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = ["//client/core/android:aether_client_core_shared"],
)

genquery(
    name = "aether_core_ios_deps_query",
    testonly = True,
    expression = "deps(//client/core/ios:aether_client_core_shared)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = ["//client/core/ios:aether_client_core_shared"],
)

genquery(
    name = "three_live_engine_android_deps_query",
    testonly = True,
    expression = "deps(" + THREE_LIVE_ANDROID_RUNTIME + ") + deps(" + THREE_LIVE_ANDROID_KERNELS + ") + deps(" + THREE_LIVE_KERNELS_SHARED + ")",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [
        THREE_LIVE_ANDROID_KERNELS,
        THREE_LIVE_ANDROID_RUNTIME,
        THREE_LIVE_KERNELS_SHARED,
    ],
)

genquery(
    name = "three_live_engine_ios_deps_query",
    testonly = True,
    expression = "deps(" + THREE_LIVE_IOS_RUNTIME + ") + deps(" + THREE_LIVE_IOS_KERNELS + ")",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [
        THREE_LIVE_IOS_KERNELS,
        THREE_LIVE_IOS_RUNTIME,
    ],
)

py_test(
    name = "three_live_one_boa_test",
    srcs = ["tests/three_live_one_boa_test.py"],
    data = [
        "test_jni/libaether_client_core_shared.so",
        "test_jni/libthree_live_kernels.rlib",
        "test_jni/libthree_live_kernels.so",
        "three-live/aether_native_view.json",
        ":aether_core_android_deps_query",
        ":aether_core_ios_deps_query",
        ":three_live_android_deps_query",
        ":three_live_engine_android_deps_query",
        ":three_live_engine_ios_deps_query",
        ":three_live_ios_deps_query",
    ],
    env = {
        "AETHER_CORE_ANDROID_DEPS": "$(rootpath :aether_core_android_deps_query)",
        "AETHER_CORE_IOS_DEPS": "$(rootpath :aether_core_ios_deps_query)",
        "AETHER_CORE_SO": "$(rootpath test_jni/libaether_client_core_shared.so)",
        "THREE_LIVE_ANDROID_DEPS": "$(rootpath :three_live_android_deps_query)",
        "THREE_LIVE_ENGINE_ANDROID_DEPS": "$(rootpath :three_live_engine_android_deps_query)",
        "THREE_LIVE_ENGINE_IOS_DEPS": "$(rootpath :three_live_engine_ios_deps_query)",
        "THREE_LIVE_IOS_DEPS": "$(rootpath :three_live_ios_deps_query)",
        "THREE_LIVE_KERNELS_RLIB": "$(rootpath test_jni/libthree_live_kernels.rlib)",
        "THREE_LIVE_KERNELS_SO": "$(rootpath test_jni/libthree_live_kernels.so)",
        "THREE_LIVE_MANIFEST": "$(rootpath three-live/aether_native_view.json)",
    },
    main = "tests/three_live_one_boa_test.py",
)

# ---------------------------------------------------------------------------
# Mermaid-Live Verification Suites: Android JNI AE2D & Web Sandbox CSP
# ---------------------------------------------------------------------------

genrule(
    name = "stage_mermaid_live_test_jni_libs",
    testonly = True,
    srcs = [
        "//client/core/android:aether_client_core_shared",
        MERMAID_LIVE_JNI_SHARED,
    ],
    outs = [
        "mermaid_test_jni/libaether_client_core_shared.so",
        "mermaid_test_jni/libmermaid_live_jni.so",
    ],
    cmd = """
mkdir -p $(@D)/mermaid_test_jni
cp $(execpath //client/core/android:aether_client_core_shared) $(execpath mermaid_test_jni/libaether_client_core_shared.so)
cp $(execpath """ + MERMAID_LIVE_JNI_SHARED + """) $(execpath mermaid_test_jni/libmermaid_live_jni.so)
""",
)

android_library(
    name = "mermaid_live_test_lib",
    testonly = True,
    srcs = ["tests/MermaidLiveViewTest.kt"],
    manifest = "tests/AndroidManifest.xml",
    deps = [
        ":mermaid_live_android",
        "//client/android/compose:aether_client_android_sdk",
        "//third_party/java/junit:junit-android",
        "//third_party/java/robolectric",
        "//third_party/java/truth:truth-android",
    ],
)

android_local_test(
    name = "mermaid_live_android_test",
    size = "medium",
    data = [":stage_mermaid_live_test_jni_libs"],
    env = {
        "LD_LIBRARY_PATH": "native_views/mermaid_test_jni",
    },
    jvm_flags = [
        "-Djava.library.path=native_views/mermaid_test_jni",
    ],
    manifest = "tests/AndroidManifest.xml",
    test_class = "com.google.aetherux.views.mermaidlive.MermaidLiveViewTest",
    deps = [
        ":mermaid_live_jni_cc",
        ":mermaid_live_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

py_test(
    name = "mermaid_live_web_sandbox_test",
    srcs = ["tests/mermaid_live_web_sandbox_test.py"],
    data = [
        "mermaid-live/web/mermaid-live-sandbox.html",
        "mermaid-live/web/mermaid_live_view.mjs",
        "mermaid-live/web/web.html",
        MERMAID_LIVE_WASM,
    ],
    env = {
        "MERMAID_SANDBOX_HTML": "$(rootpath mermaid-live/web/mermaid-live-sandbox.html)",
        "MERMAID_VIEW_MJS": "$(rootpath mermaid-live/web/mermaid_live_view.mjs)",
        "MERMAID_WASM": "$(rootpath " + MERMAID_LIVE_WASM + ")",
        "MERMAID_WEB_HTML": "$(rootpath mermaid-live/web/web.html)",
    },
    main = "tests/mermaid_live_web_sandbox_test.py",
)
