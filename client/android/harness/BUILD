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
load("//build_defs:config.bzl", "project_path")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "app/build.gradle.kts",
    "app/src/main/AndroidManifest.xml",
    "settings.gradle.kts",
])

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

# The registry `scaffolder.py` stages for an app with no native view packages.
genrule(
    name = "empty_native_views_registry",
    # Under its package path: lint wants a Kotlin file where its package says it is.
    outs = ["generated/com/google/aetherux/app/native/NativeViewsRegistry.kt"],
    cmd = "$(execpath //tools:native_view_stager) " +
          "empty-registry --platform android --out $@",
    tools = ["//tools:native_view_stager"],
)

# The `AppHostFunctions` `scaffolder.py` stages for an app with no `src/host_functions/android.kt`.
genrule(
    name = "empty_app_host_functions",
    outs = ["generated/com/google/aetherux/app/host/AppHostFunctions.kt"],
    cmd = "$(execpath //tools:native_view_stager) " +
          "empty-host-functions --platform android --out $@",
    tools = ["//tools:native_view_stager"],
)

# Compile-check for the Android host harness sources, the way the iOS harness has one. The app
# itself is built by Gradle from out-of-tree staged harnesses (`scaffolder.py --prebuild`); this
# target exists so Bazel catches API drift against the SDK.
android_library(
    name = "aetherux_app_compile_check",
    srcs = glob(["app/src/main/java/**/*.kt"]) + [
        ":empty_app_host_functions",
        ":empty_native_views_registry",
    ],
    deps = [
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_activity_compose",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
    ],
)

android_library(
    name = "aetherux_harness_test_lib",
    testonly = True,
    srcs = ["test/HarnessSessionTest.kt"],
    deps = [
        ":aetherux_app_compile_check",
        "//client/android/compose:aether_client_android_sdk",
        "//client/android/compose:aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_test_core",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aetherux_harness_test",
    size = "large",
    data = [
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.app.HarnessSessionTest",
    deps = [
        ":aetherux_harness_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)
