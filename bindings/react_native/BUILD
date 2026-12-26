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

# The React Native package (@aetherux/react-native). npm, Gradle, and
# CocoaPods build the package itself; these targets compile and test its
# React Native-free parts against the Aether SDKs:
#
# - Android: AetherReactView.kt, which the view manager wraps.
# - iOS: AetherHostBridge.swift, which the Fabric component view wraps.
# - The native SDK staging script.
#
# The view manager, the component view, and the TypeScript are checked by the
# React Native workflow in .github/workflows/react_native.yml.

load("//build_defs:android.bzl", "android_library", "android_local_test")
load("//build_defs:apple.bzl", "ios_build_test", "ios_unit_test", "swift_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:python.bzl", "py_test")
load("//build_defs:typescript.bzl", "disable_taze")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:private"],
)

disable_taze(reason = "The TypeScript is an npm package built and tested with npm.")

filegroup(
    name = "oss_sources",
    srcs = glob(
        ["**/*"],
        exclude = [
            # Release copies it with the tree; source-reference tools treat it as missing.
            ".gitignore",
            "node_modules/**",
            "example/app/**",
            "ios/vendor/**",
        ],
    ),
    visibility = ["//:__subpackages__"],
)

android_library(
    name = "aether_react_view",
    srcs = ["android/src/main/java/com/google/aetherux/reactnative/AetherReactView.kt"],
    deps = ["//client/android/compose:aether_client_android_sdk"],
)

android_library(
    name = "aether_react_view_test_lib",
    testonly = True,
    srcs = ["android/test/AetherReactViewTest.kt"],
    # The test lives beside the package's Gradle sources, not under a path that spells its package.
    disable_lint_checks = ["PackageName"],
    deps = [
        ":aether_react_view",
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_test_core",
        "//deps/java:androidx_test_ext_junit",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_react_view_test",
    size = "medium",
    data = ["//client/core/android:aether_client_core_shared"],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "android/test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.reactnative.AetherReactViewTest",
    deps = [
        ":aether_react_view_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

swift_library(
    name = "aether_host_bridge",
    srcs = ["ios/AetherHostBridge.swift"],
    module_name = "AetherHostBridge",
    tags = ["manual"],
    deps = [
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Combine",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
    ],
)

ios_build_test(
    name = "aether_host_bridge_build_test",
    minimum_os_version = "26.0",
    targets = [":aether_host_bridge"],
)

swift_library(
    name = "aether_host_bridge_test_lib",
    testonly = True,
    srcs = ["ios/test/AetherHostBridgeTest.swift"],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_host_bridge",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Foundation",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
    ],
)

ios_unit_test(
    name = "aether_host_bridge_test",
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_host_bridge_test_lib",
    ],
)

py_test(
    name = "stage_native_sdk_test",
    srcs = ["scripts/stage_native_sdk_test.py"],
    data = [
        "scripts/stage_native_sdk.py",
        "//client/core/ios:aether_client_swift_bindings",
        "//client/ios/swiftui:sdk_swift_sources",
    ],
    main = "scripts/stage_native_sdk_test.py",
)
