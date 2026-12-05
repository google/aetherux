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

load("//build_defs:apple.bzl", "ios_unit_test", "macos_unit_test", "swift_library")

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
    features = [
        "-layering_check",
        "-swift.layering_check",
        "-swift.enable_v6",
    ],
    tags = ["manual"],
    deps = [
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UserNotifications",
        "//deps/apple:os",
    ] + select({
        "//build_defs:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//deps/apple:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:UIKit",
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
    features = [
        "-layering_check",
        "-swift.layering_check",
        "-swift.enable_v6",
    ],
    module_name = "AetherUXHarness",
    tags = ["manual"],
    deps = [
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UserNotifications",
        "//deps/apple:os",
    ] + select({
        "//build_defs:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//deps/apple:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:UIKit",
        ],
    }),
)

swift_library(
    name = "aetherux_harness_test_lib",
    testonly = 1,
    srcs = ["test/HarnessSessionTest.swift"],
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
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ] + select({
        "//build_defs:macos": [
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
    runner = "//deps/platform:ios_test_runner",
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
