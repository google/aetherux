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
load("//build_defs:apple.bzl", "ios_unit_test", "swift_library")
load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:config.bzl", "OPEN_SOURCE", "project_path")
load("//build_defs:python.bzl", "py_test")
load("//build_defs:rust.bzl", "rust_test")
load(
    ":d3-live/engine.bzl",
    "D3_LIVE_CHUNK_IDS",
    "D3_LIVE_CHUNK_IIFE",
    "D3_LIVE_ENGINE_BUNDLE",
    "D3_LIVE_INTERACTION_ESM",
    "D3_LIVE_IOS_KERNELS_C",
    "D3_LIVE_KERNELS_SHARED",
    "D3_LIVE_WEB_CHUNKS",
    "D3_LIVE_WEB_ESM",
)
load(":defs.bzl", "aether_native_view", "aether_native_view_aot_registry", "aether_native_view_vendor_set")
load(":dialects.bzl", "FLUTTER_DIALECT_LIBRARIES")
load(
    ":mermaid-live/engine.bzl",
    "MERMAID_LIVE_IOS_C",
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
    "THREE_LIVE_KITS_BUNDLE",
    "THREE_LIVE_ROOT",
    "THREE_LIVE_WEB",
    "THREE_LIVE_WEB_KITS",
    "THREE_LIVE_WEB_PLUGINS",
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

# Every package's manifest as one JSON array (`[{"dir": ..., "manifest": {...}}]`),
# embedded by `registry:aether_native_view_registry` so compilers, SSR and the
# server know the first-party packages without naming any of them.
genrule(
    name = "registry_manifests",
    srcs = [":manifests"],
    outs = ["registry_manifests.json"],
    cmd = """
    out=$@
    printf '[' > $$out
    sep=''
    for f in $$(echo $(SRCS) | tr ' ' '\\n' | sort); do
      d=$$(basename $$(dirname $$f))
      printf '%s{"dir":"%s","manifest":' "$$sep" "$$d" >> $$out
      cat $$f >> $$out
      printf '}' >> $$out
      sep=','
    done
    printf ']' >> $$out
    """,
)

# The TypeScript files at the top of each package, for the manifest's `module`
# (README.md §8.5), embedded by `registry:aether_native_view_registry`. Each file
# starts with a `// aether-package-file: <dir>/<file>` line.
genrule(
    name = "registry_modules",
    srcs = glob(
        [
            "*/*.ts",
            "*/*.tsx",
        ],
        allow_empty = True,
        exclude = [
            "*/*.d.ts",
            "*/fallback.tsx",
        ],
    ),
    outs = ["registry_modules.txt"],
    cmd = """
    out=$@
    : > $$out
    for f in $$(echo $(SRCS) | tr ' ' '\\n' | sort); do
      d=$$(basename $$(dirname $$f))
      printf '// aether-package-file: %s/%s\\n' "$$d" "$$(basename $$f)" >> $$out
      cat $$f >> $$out
      printf '\\n' >> $$out
    done
    """,
)

# Each package's authoring stubs (`<pkg>/dialects/`, README.md §8.4), compiled
# into the dialect compilers' editor stubs (`compilers/compose:aether_stubs`,
# `compilers/swiftui:aether_swift_dsl`) and the Flutter compiler's signature
# table.
filegroup(
    name = "compose_dialect_stubs",
    srcs = glob(["*/dialects/*.kt"]),
)

filegroup(
    name = "swiftui_dialect_stubs",
    srcs = glob(["*/dialects/*.swift"]),
)

filegroup(
    name = "flutter_dialect_stubs",
    srcs = glob(["*/dialects/*.dart"]),
)

# Every package's Flutter stub as one source the Flutter compiler embeds
# (`AETHER_FLUTTER_DIALECT_STUBS`); each file starts with a `// file:` line.
genrule(
    name = "flutter_dialect_stubs_bundle",
    srcs = [":flutter_dialect_stubs"],
    outs = ["flutter_dialect_stubs.dart"],
    cmd = """
    out=$@
    : > $$out
    for f in $$(echo $(SRCS) | tr ' ' '\\n' | sort); do
      printf '// file: %s\\n' "$$(basename $$f)" >> $$out
      cat $$f >> $$out
      printf '\\n' >> $$out
    done
    """,
)

py_test(
    name = "three_live_bridge_attrs_test",
    size = "small",
    srcs = ["tests/three_live_bridge_attrs_test.py"],
    data = [
        "three-live/aether_native_view.json",
        "three-live/android/ThreeLiveView.kt",
        "three-live/index.d.ts",
        "three-live/ios/ThreeLiveView.swift",
        "three-live/web/three_live_view.js",
        "three-live/web/web.html",
    ],
)

py_test(
    name = "dialect_stubs_test",
    size = "small",
    srcs = ["tests/dialect_stubs_test.py"],
    args = ["%s/dialects/%s.dart" % (d, lib) for d, lib in sorted(FLUTTER_DIALECT_LIBRARIES.items())],
    data = [":flutter_dialect_stubs"],
)

# Every first-party package's Bazel-built `web.vendor` files: the default
# `aether_app_dist(native_view_vendor = ...)`. A package with `web_vendor` adds
# its `:<name>_web_vendor` here.
aether_native_view_vendor_set(
    name = "all_web_vendor",
    deps = [
        ":d3_live_web_vendor",
        ":mermaid_live_web_vendor",
        ":three_live_web_vendor",
    ],
)

# The packages' ahead-of-time compilers (manifest `aot`, README.md §8.3),
# looked up by package name. A package with an `aot/` crate adds it here;
# `registry:aether_native_view_registry_test` checks this matches the manifests.
NATIVE_VIEW_AOT_CRATES = {
    "@aether/d3-live": "//native_views/d3-live/aot:d3_live_aot",
    "@aether/mermaid-live": "//native_views/mermaid-live/aot:mermaid_live_aot",
}

aether_native_view_aot_registry(
    name = "aether_native_view_aot_registry",
    crates = NATIVE_VIEW_AOT_CRATES,
)

exports_files([
    "game/js/game_runtime.js",
    "README.md",
    "aether_native_view.schema.json",
    "d3-live/engine.bzl",
    "mermaid-live/engine.bzl",
    "three-live/engine.bzl",
])

# `@aether/lottie`. The web player (lottie-web light) is staged by the build
# (manifest `web.vendor`).
aether_native_view(
    name = "lottie",
    android_deps = [
        "//deps/java:lottie",
        "//deps/java:lottie_compose",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
    ],
    android_srcs = ["lottie/android/LottieView.kt"],
    ios_deps = [
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:Lottie",
    ],
    ios_srcs = ["lottie/ios/LottieView.swift"],
    package_dir = "lottie",
)

# `@aether/spatial-panel`: Contract 4 ("children": true) container native view
# projecting Aether UI children into 3D space (WebXR, visionOS RealityView,
# Android XR SceneCore) with automatic 2D progressive fallback.
aether_native_view(
    name = "spatial_panel",
    android_deps = [
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
    android_srcs = ["spatial-panel/android/SpatialPanelView.kt"],
    ios_deps = [
        "//client/core/ios:aether_client_core_swift_lib",
        "//deps/apple:Combine",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
    ios_srcs = ["spatial-panel/ios/SpatialPanelView.swift"],
    package_dir = "spatial-panel",
)

# `@aether/maps` and `@aether/three-live`: Maps SDK on Android and Filament /
# RealityKit scene runtimes for ThreeLive are built through Gradle / SPM from
# the manifest, while `@aether/maps` on iOS uses system MapKit in Bazel.
aether_native_view(
    name = "maps",
    ios_deps = [
        "//deps/apple:MapKit",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
    ],
    ios_srcs = ["maps/ios/NativeMapView.swift"],
    package_dir = "maps",
)

# Stages the hosted `ThreeEngine` bundle, all-in-one domain kits bundle, and its
# Aether v1 host bridge/init scripts for Bazel Android/iOS builds
# (`aether_three_live/...`).
genrule(
    name = "three_live_hosted_assets",
    srcs = [
        "three-live/js/three_live_host_bridge.js",
        THREE_LIVE_COMPILER_BUNDLE,
        THREE_LIVE_KITS_BUNDLE,
        "three-live/js/three_live_host_init.js",
    ],
    outs = [
        "three_live_hosted_assets/aether_three_live/three_live_host_bridge.js",
        "three_live_hosted_assets/aether_three_live/three-live-compiler-bundle.min.js",
        "three_live_hosted_assets/aether_three_live/three-live-kits.min.js",
        "three_live_hosted_assets/aether_three_live/three_live_host_init.js",
    ],
    cmd = """
mkdir -p $(@D)/three_live_hosted_assets/aether_three_live
cp $(execpath three-live/js/three_live_host_bridge.js) $(execpath three_live_hosted_assets/aether_three_live/three_live_host_bridge.js)
cp $(execpath """ + THREE_LIVE_COMPILER_BUNDLE + """) $(execpath three_live_hosted_assets/aether_three_live/three-live-compiler-bundle.min.js)
cp $(execpath """ + THREE_LIVE_KITS_BUNDLE + """) $(execpath three_live_hosted_assets/aether_three_live/three-live-kits.min.js)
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
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_lifecycle_common",
        "//deps/java:kotlinx_coroutines",
    ],
    android_manifest = "three-live/android/AndroidManifest.xml",
    android_srcs = [
        "three-live/android/ThreeLiveAnimationBridge.kt",
        "three-live/android/ThreeLiveHostFunctions.kt",
        "three-live/android/ThreeLiveHostedBackend.kt",
        "three-live/android/ThreeLiveRoboticsBridge.kt",
        "three-live/android/ThreeLiveSpatialHostBridge.kt",
        "three-live/android/ThreeLiveView.kt",
    ],
    ios_data = [":three_live_hosted_assets"],
    ios_deps = [
        THREE_LIVE_IOS_KERNELS,
        THREE_LIVE_IOS_RUNTIME,
        "//client/core/ios:aether_client_core_swift_lib",
        "//deps/apple:Combine",
        "//deps/apple:Compression",
        "//deps/apple:Foundation",
        "//deps/apple:RealityKit",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
    ],
    ios_module_aliases = {
        "ThreeLiveKernels": THREE_LIVE_IOS_KERNELS_MODULE,
        "ThreeLiveKernelsC": THREE_LIVE_IOS_KERNELS_C_MODULE,
        "ThreeLiveRuntime": THREE_LIVE_IOS_RUNTIME_MODULE,
    },
    ios_srcs = [
        "three-live/ios/ThreeLiveAnimationBridge.swift",
        "three-live/ios/ThreeLiveHostFunctions.swift",
        "three-live/ios/ThreeLiveHostedBackend.swift",
        "three-live/ios/ThreeLiveRoboticsBridge.swift",
        "three-live/ios/ThreeLiveView.swift",
    ],
    package_dir = "three-live",
    web_vendor = {
        "three-live-compiler-bundle.min.js": THREE_LIVE_COMPILER_BUNDLE,
        "three-live-full.js": THREE_LIVE_WEB,
    } | THREE_LIVE_WEB_KITS | THREE_LIVE_WEB_PLUGINS,
)

# `@aether/game`: compiles the iOS view. Apps build the package from its manifest
# (Gradle, SwiftPM), which gets the simulation library from the three-live
# release. Only the open-source build has that library's Swift API.
[
    aether_native_view(
        name = "game",
        ios_deps = [
            THREE_LIVE_IOS_RUNTIME,
            THREE_LIVE_ROOT + "/mobile:ThreeLiveSimulation",
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:Foundation",
            "//deps/apple:QuartzCore",
            "//deps/apple:RealityKit",
            "//deps/apple:SwiftUI",
            "//deps/apple:UIKit",
        ],
        ios_module_aliases = {
            "ThreeLiveRuntime": THREE_LIVE_IOS_RUNTIME_MODULE,
            "ThreeLiveSimulation": "three_live_mobile_ThreeLiveSimulation",
        },
        ios_srcs = [
            "game/ios/GamePlayer.swift",
            "game/ios/GameView.swift",
        ],
        package_dir = "game",
    )
    for _ in ([1] if OPEN_SOURCE else [])
]

# `@aether/media-player`: Media3 / ExoPlayer on Android is built through Gradle
# from the manifest (`android.maven`), while iOS uses system AVFoundation / AVKit
# in Bazel.
aether_native_view(
    name = "media_player",
    ios_deps = [
        "//deps/apple:AVFoundation",
        "//deps/apple:AVKit",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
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
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_geometry",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
    android_manifest = "mermaid-live/android/AndroidManifest.xml",
    android_srcs = [
        "mermaid-live/android/MermaidLiveFfi.kt",
        "mermaid-live/android/MermaidLiveView.kt",
    ],
    ios_deps = [
        MERMAID_LIVE_IOS_C,
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
    ios_srcs = [
        "mermaid-live/ios/MermaidLiveView.swift",
    ],
    package_dir = "mermaid-live",
    web_vendor = {
        "mermaid_live.wasm": MERMAID_LIVE_WASM,
    },
)

# Stages the hosted `D3LiveEngine` bundle, its Aether v1 host bridge script,
# and the 7 on-demand specialist chunks for Bazel Android/iOS builds
# (`aether_d3_live/...`).
genrule(
    name = "d3_live_hosted_assets",
    srcs = [
        D3_LIVE_ENGINE_BUNDLE,
        "d3-live/js/d3_live_host_bridge.js",
    ] + [D3_LIVE_CHUNK_IIFE[cid] for cid in D3_LIVE_CHUNK_IDS],
    outs = [
        "d3_live_hosted_assets/aether_d3_live/d3-live-engine.min.js",
        "d3_live_hosted_assets/aether_d3_live/d3_live_host_bridge.js",
    ] + [
        "d3_live_hosted_assets/aether_d3_live/d3-live-chunk-" + cid + ".min.js"
        for cid in D3_LIVE_CHUNK_IDS
    ],
    cmd = "\n".join([
        "mkdir -p $(@D)/d3_live_hosted_assets/aether_d3_live",
        "cp $(execpath " + D3_LIVE_ENGINE_BUNDLE + ") $(execpath d3_live_hosted_assets/aether_d3_live/d3-live-engine.min.js)",
        "cp $(execpath d3-live/js/d3_live_host_bridge.js) $(execpath d3_live_hosted_assets/aether_d3_live/d3_live_host_bridge.js)",
    ] + [
        "cp $(execpath " + D3_LIVE_CHUNK_IIFE[cid] + ") $(execpath d3_live_hosted_assets/aether_d3_live/d3-live-chunk-" + cid + ".min.js)"
        for cid in D3_LIVE_CHUNK_IDS
    ]),
)

# `@aether/d3-live`: executes D3 v7 scripts inside Aether's single Boa runtime
# + `Ae2dCanvasPlayer` on Android and iOS (zero extra JS engine; only the
# Boa-free `d3-live` kernel extension) and inside a sandboxed iframe / custom
# element on Web.
# Boa-free C ABI v1 Delaunay / contours kernels (`libd3_live_kernels_shared.so`) for `dlopen`.
cc_library(
    name = "d3_live_kernels_shared_cc",
    srcs = [D3_LIVE_KERNELS_SHARED],
    alwayslink = 1,
)

aether_native_view(
    name = "d3_live",
    package_name = "@aether/d3-live",
    android_assets = [":d3_live_hosted_assets"],
    android_assets_dir = "d3_live_hosted_assets",
    android_deps = [
        ":d3_live_kernels_shared_cc",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
    android_manifest = "d3-live/android/AndroidManifest.xml",
    android_srcs = [
        "d3-live/android/D3LiveView.kt",
    ],
    ios_data = [":d3_live_hosted_assets"],
    ios_deps = [
        D3_LIVE_IOS_KERNELS_C,
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
    ],
    ios_srcs = [
        "d3-live/ios/D3LiveView.swift",
    ],
    package_dir = "d3-live",
    web_vendor = {
        "d3-live-engine.min.js": D3_LIVE_ENGINE_BUNDLE,
        "d3-live-interaction.min.mjs": D3_LIVE_INTERACTION_ESM,
        "d3-live.min.mjs": D3_LIVE_WEB_ESM,
    } | D3_LIVE_WEB_CHUNKS,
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
        THREE_LIVE_KITS_BUNDLE,
    ],
    edition = "2021",
    rustc_env = {
        "THREE_LIVE_BRIDGE_JS": "$(execpath three-live/js/three_live_host_bridge.js)",
        "THREE_LIVE_BUNDLE_JS": "$(execpath " + THREE_LIVE_COMPILER_BUNDLE + ")",
        "THREE_LIVE_INIT_JS": "$(execpath three-live/js/three_live_host_init.js)",
        "THREE_LIVE_KITS_JS": "$(execpath " + THREE_LIVE_KITS_BUNDLE + ")",
        "THREE_LIVE_REQUIREMENTS_JSON": "$(execpath " + THREE_LIVE_ENGINE_REQUIREMENTS + ")",
    },
    deps = [
        THREE_LIVE_COMPILER_LIB,
        "//client/core/ios:aether_client_core_shared",
        "//deps/rust:serde_json",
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
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "three_live_hosted_backend_android_test",
    size = "medium",
    data = [
        ":stage_three_live_test_jni_libs",
    ],
    env = {
        "LD_LIBRARY_PATH": project_path("native_views/test_jni"),
    },
    jvm_flags = [
        "-Djava.library.path=" + project_path("native_views/test_jni"),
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
    type_checking = True,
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
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "mermaid_live_android_test",
    size = "medium",
    data = [":stage_mermaid_live_test_jni_libs"],
    env = {
        "LD_LIBRARY_PATH": project_path("native_views/mermaid_test_jni"),
    },
    jvm_flags = [
        "-Djava.library.path=" + project_path("native_views/mermaid_test_jni"),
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
    type_checking = True,
)

# ---------------------------------------------------------------------------
# D3-Live Verification Suites: One-Boa, Android Hosted AE2D & Web Sandbox CSP
# ---------------------------------------------------------------------------

genquery(
    name = "d3_live_android_deps_query",
    testonly = True,
    expression = "deps(//native_views:d3_live_android)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":d3_live_android"],
)

genquery(
    name = "d3_live_ios_deps_query",
    testonly = True,
    expression = "deps(//native_views:d3_live_ios)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":d3_live_ios"],
)

py_test(
    name = "d3_live_one_boa_test",
    srcs = ["tests/d3_live_one_boa_test.py"],
    data = [
        "d3-live/aether_native_view.json",
        ":aether_core_android_deps_query",
        ":aether_core_ios_deps_query",
        ":d3_live_android_deps_query",
        ":d3_live_ios_deps_query",
    ],
    env = {
        "AETHER_CORE_ANDROID_DEPS": "$(rootpath :aether_core_android_deps_query)",
        "AETHER_CORE_IOS_DEPS": "$(rootpath :aether_core_ios_deps_query)",
        "D3_LIVE_ANDROID_DEPS": "$(rootpath :d3_live_android_deps_query)",
        "D3_LIVE_IOS_DEPS": "$(rootpath :d3_live_ios_deps_query)",
        "D3_LIVE_MANIFEST": "$(rootpath d3-live/aether_native_view.json)",
    },
    main = "tests/d3_live_one_boa_test.py",
    type_checking = True,
)

genrule(
    name = "stage_d3_live_test_jni_libs",
    testonly = True,
    srcs = [
        "//client/core/android:aether_client_core_shared",
        D3_LIVE_KERNELS_SHARED,
    ],
    outs = [
        "d3_test_jni/libaether_client_core_shared.so",
        "d3_test_jni/libd3_live_kernels_shared.so",
    ],
    cmd = """
mkdir -p $(@D)/d3_test_jni
cp $(execpath //client/core/android:aether_client_core_shared) $(execpath d3_test_jni/libaether_client_core_shared.so)
cp $(execpath """ + D3_LIVE_KERNELS_SHARED + """) $(execpath d3_test_jni/libd3_live_kernels_shared.so)
""",
)

android_library(
    name = "d3_live_test_lib",
    testonly = True,
    srcs = ["tests/D3LiveViewTest.kt"],
    manifest = "tests/AndroidManifest.xml",
    deps = [
        ":d3_live_android",
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "d3_live_android_test",
    size = "medium",
    data = [":stage_d3_live_test_jni_libs"],
    env = {
        "LD_LIBRARY_PATH": project_path("native_views/d3_test_jni"),
    },
    jvm_flags = [
        "-Djava.library.path=" + project_path("native_views/d3_test_jni"),
    ],
    manifest = "tests/AndroidManifest.xml",
    test_class = "com.google.aetherux.views.d3live.D3LiveViewTest",
    deps = [
        ":d3_live_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

py_test(
    name = "d3_live_web_sandbox_test",
    srcs = ["tests/d3_live_web_sandbox_test.py"],
    data = [
        "d3-live/web/d3-live-sandbox.html",
        "d3-live/web/d3_live_view.mjs",
        "d3-live/web/web.html",
        D3_LIVE_ENGINE_BUNDLE,
    ],
    env = {
        "D3_ENGINE_BUNDLE": "$(rootpath " + D3_LIVE_ENGINE_BUNDLE + ")",
        "D3_SANDBOX_HTML": "$(rootpath d3-live/web/d3-live-sandbox.html)",
        "D3_VIEW_MJS": "$(rootpath d3-live/web/d3_live_view.mjs)",
        "D3_WEB_HTML": "$(rootpath d3-live/web/web.html)",
    },
    main = "tests/d3_live_web_sandbox_test.py",
    type_checking = True,
)

# ---------------------------------------------------------------------------
# SpatialPanel Verification Suites (Contract 4 container native view)
# ---------------------------------------------------------------------------

genrule(
    name = "stage_spatial_panel_test_jni_libs",
    testonly = True,
    srcs = [
        "//client/core/android:aether_client_core_shared",
    ],
    outs = [
        "spatial_panel_test_jni/libaether_client_core_shared.so",
    ],
    cmd = """
mkdir -p $(@D)/spatial_panel_test_jni
cp $(execpath //client/core/android:aether_client_core_shared) $(execpath spatial_panel_test_jni/libaether_client_core_shared.so)
""",
)

android_library(
    name = "spatial_panel_test_lib",
    testonly = True,
    srcs = ["tests/SpatialPanelViewTest.kt"],
    manifest = "tests/AndroidManifest.xml",
    deps = [
        ":spatial_panel_android",
        ":three_live_android",
        THREE_LIVE_ANDROID_RUNTIME,
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "spatial_panel_android_test",
    size = "small",
    data = [":stage_spatial_panel_test_jni_libs"],
    env = {
        "LD_LIBRARY_PATH": project_path("native_views/spatial_panel_test_jni"),
    },
    jvm_flags = [
        "-Djava.library.path=" + project_path("native_views/spatial_panel_test_jni"),
    ],
    manifest = "tests/AndroidManifest.xml",
    test_class = "com.google.aetherux.views.spatialpanel.SpatialPanelViewTest",
    deps = [
        ":spatial_panel_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

py_test(
    name = "spatial_panel_web_test",
    size = "small",
    srcs = ["tests/spatial_panel_web_test.py"],
    data = [
        "spatial-panel/aether_native_view.json",
        "spatial-panel/index.d.ts",
        "spatial-panel/web/spatial_panel.mjs",
        "spatial-panel/web/web.html",
    ],
    env = {
        "SPATIAL_PANEL_MANIFEST": "$(rootpath spatial-panel/aether_native_view.json)",
        "SPATIAL_PANEL_DTS": "$(rootpath spatial-panel/index.d.ts)",
        "SPATIAL_PANEL_MJS": "$(rootpath spatial-panel/web/spatial_panel.mjs)",
        "SPATIAL_PANEL_WEB_HTML": "$(rootpath spatial-panel/web/web.html)",
    },
    main = "tests/spatial_panel_web_test.py",
    type_checking = True,
)

swift_library(
    name = "spatial_panel_ios_test_lib",
    testonly = 1,
    srcs = ["tests/SpatialPanelViewTest.swift"],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":spatial_panel_ios",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Combine",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "spatial_panel_ios_test",
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = [
        "ios",
        "resources:aether_ios_swiftui_suite:1",
    ],
    deps = [":spatial_panel_ios_test_lib"],
)
