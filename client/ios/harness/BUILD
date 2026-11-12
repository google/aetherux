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

load("//tools/build_defs/apple:ios.bzl", "ios_unit_test")
load("//tools/build_defs/apple:macos.bzl", "macos_unit_test")
load("//tools/build_defs/swift:swift_library.bzl", "swift_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "Info.plist",
    "Package.swift",
])

# Compile-check for the canonical iOS host harness sources. The app itself is
# built via SPM/Xcode (see Package.swift) from out-of-tree staged harnesses;
# this target exists so `bazel build` catches API drift against the SDK.
# The registry `scaffolder.py` stages for an app with no native view packages.
genrule(
    name = "empty_native_views_registry",
    outs = ["NativeViewsRegistry.swift"],
    cmd = "$(location //tools:native_view_stager) " +
          "empty-registry --platform ios --out $@",
    tools = ["//tools:native_view_stager"],
)

# The `AppHostFunctions` `scaffolder.py` stages for an app with no `src/host_functions/ios.swift`.
genrule(
    name = "empty_app_host_functions",
    outs = ["AppHostFunctions.swift"],
    cmd = "$(location //tools:native_view_stager) " +
          "empty-host-functions --platform ios --out $@",
    tools = ["//tools:native_view_stager"],
)

swift_library(
    name = "aetherux_app_compile_check",
    srcs = glob(["Sources/**/*.swift"]) + [
        ":empty_app_host_functions",
        ":empty_native_views_registry",
    ],
    copts = [
        "-module-alias",
        "AetherUXSdk=experimental_users_binghamj_aether_ux_client_ios_swiftui_aether_client_ios_sdk_lib",
    ] + select({
        "@platforms//os:macos": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_macos_aether_client_core_swift_lib",
        ],
        "//conditions:default": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_ios_aether_client_core_swift_lib",
        ],
    }),
    features = [
        "-layering_check",
        "-swift.layering_check",
        "-swift.enable_v6",
    ],
    tags = ["manual"],
    deps = [
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UserNotifications",
        "//third_party/apple_frameworks:os",
    ] + select({
        "@platforms//os:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//third_party/apple_frameworks:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//third_party/apple_frameworks:UIKit",
        ],
    }),
)

# The harness model and views without the `@main` app (`Sources/AetherApp.swift`), so a unit test
# bundle can link them. `AetherApp.swift` refers to `ContentView` in its own module, so the compile
# check above keeps compiling every source together, as Xcode does.
swift_library(
    name = "aetherux_harness_lib",
    testonly = 1,
    srcs = [
        "Sources/ContentView.swift",
        ":empty_app_host_functions",
        ":empty_native_views_registry",
    ],
    copts = [
        "-module-alias",
        "AetherUXSdk=experimental_users_binghamj_aether_ux_client_ios_swiftui_aether_client_ios_sdk_lib",
    ] + select({
        "@platforms//os:macos": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_macos_aether_client_core_swift_lib",
        ],
        "//conditions:default": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_ios_aether_client_core_swift_lib",
        ],
    }),
    features = [
        "-layering_check",
        "-swift.layering_check",
        "-swift.enable_v6",
    ],
    tags = ["manual"],
    deps = [
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:SwiftUI",
        "//third_party/apple_frameworks:UserNotifications",
        "//third_party/apple_frameworks:os",
    ] + select({
        "@platforms//os:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//third_party/apple_frameworks:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//third_party/apple_frameworks:UIKit",
        ],
    }),
)

swift_library(
    name = "aetherux_harness_test_lib",
    testonly = 1,
    srcs = ["test/HarnessSessionTest.swift"],
    copts = [
        "-module-alias",
        "AetherProtocol=experimental_users_binghamj_aether_ux_protocol_AetherProtocol",
        "-module-alias",
        "AetherUXHarness=experimental_users_binghamj_aether_ux_client_ios_harness_aetherux_harness_lib",
        "-module-alias",
        "AetherUXSdk=experimental_users_binghamj_aether_ux_client_ios_swiftui_aether_client_ios_sdk_lib",
        "-module-alias",
        "aether_devtools=experimental_users_binghamj_aether_ux_client_ios_devtools_aether_devtools_swift_lib",
    ] + select({
        "@platforms//os:macos": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_macos_aether_client_core_swift_lib",
        ],
        "//conditions:default": [
            "-module-alias",
            "aether_client_core_shared=experimental_users_binghamj_aether_ux_client_core_ios_aether_client_core_swift_lib",
        ],
    }),
    features = [
        "-layering_check",
        "-swift.layering_check",
        "-swift.enable_v6",
    ],
    tags = ["manual"],
    deps = [
        ":aetherux_harness_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//protocol:AetherProtocol",
        "//third_party/apple_frameworks:Foundation",
        "//third_party/apple_frameworks:XCTest",
        "//third_party/swift/swift_protobuf:SwiftProtobuf",
    ] + select({
        "@platforms//os:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
        ],
    }),
)

# Sessions, the open confirmation, remembered choices, consent prompts and session hot reload.
ios_unit_test(
    name = "aetherux_harness_test",
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "16.0",
    runner = "//testing/utp/ios:IOS_LATEST",
    tags = ["ios"],
    deps = [":aetherux_harness_test_lib"],
)

macos_unit_test(
    name = "aetherux_harness_macos_test",
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "14.0",
    deps = [":aetherux_harness_test_lib"],
)

filegroup(
    name = "harness_files",
    srcs = glob(
        ["**/*"],
        exclude = [
            "BUILD",
            "test/**",
        ],
    ),
)
