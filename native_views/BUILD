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

load(":defs.bzl", "aether_native_view")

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

aether_native_view(
    name = "three_live",
    android_deps = [
        "//three_live/mobile:threelive_android",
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
    android_srcs = ["three-live/android/ThreeLiveView.kt"],
    ios_deps = [
        "//three_live/mobile:ThreeLiveCompiler",
        "//third_party/apple_frameworks:Combine",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:RealityKit",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UIKit",
    ],
    ios_module_aliases = {
        "ThreeLiveCompiler": "experimental_users_binghamj_three_live_mobile_ThreeLiveCompiler",
    },
    ios_srcs = ["three-live/ios/ThreeLiveView.swift"],
    package_dir = "three-live",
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
