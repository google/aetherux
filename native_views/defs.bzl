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

"""`aether_native_view`: Bazel targets for a native view package (README.md §8)."""

load("//tools/build_defs/android:rules.bzl", "android_library")
load("//tools/build_defs/apple:ios.bzl", "ios_build_test")
load("//tools/build_defs/swift:swift_library.bzl", "swift_library")

_AETHER = "//aether_ux"
_ANDROID_SDK = _AETHER + "/client/android/compose:aether_client_android_sdk"
_IOS_SDK = _AETHER + "/client/ios/swiftui:aether_client_ios_sdk_lib"
_IOS_SDK_MODULE = "experimental_users_binghamj_aether_ux_client_ios_swiftui_aether_client_ios_sdk_lib"

def aether_native_view(
        name,
        package_dir,
        android_srcs = [],
        android_deps = [],
        ios_srcs = [],
        ios_deps = [],
        ios_module_aliases = {},
        **kwargs):
    """Declares a native view package's targets.

    Produces `:<name>_manifest` and `:<name>_web` (filegroups), plus
    `:<name>_android` (android_library on the Android SDK) and `:<name>_ios`
    (swift_library on the iOS SDK, which the sources import as `AetherUXSdk`)
    when the package has sources for that platform. The manifest stays the
    source of truth for apps; these targets let google3 build and depend on a
    package directly.

    Args:
      name: Target name prefix.
      package_dir: The package directory, relative to this BUILD file.
      android_srcs: Kotlin sources (the manifest's `android.sources`).
      android_deps: The manifest's `android.bazel_deps`.
      ios_srcs: Swift sources (the manifest's `ios.sources`).
      ios_deps: The manifest's `ios.bazel_deps`.
      ios_module_aliases: Extra `-module-alias` pairs (`{"Lottie": "<module>"}`).
      **kwargs: Passed to every target (e.g. `tags`).
    """
    native.filegroup(
        name = name + "_manifest",
        srcs = [package_dir + "/aether_native_view.json"],
        **kwargs
    )
    native.filegroup(
        name = name + "_web",
        srcs = native.glob([package_dir + "/web/**"]),
        **kwargs
    )
    if android_srcs:
        android_library(
            name = name + "_android",
            srcs = android_srcs,
            deps = [_ANDROID_SDK] + android_deps,
            **kwargs
        )
    if ios_srcs:
        aliases = dict({"AetherUXSdk": _IOS_SDK_MODULE}, **ios_module_aliases)
        copts = []
        for alias, module in sorted(aliases.items()):
            copts += ["-module-alias", alias + "=" + module]
        tags = kwargs.pop("tags", [])
        swift_library(
            name = name + "_ios",
            srcs = ios_srcs,
            copts = copts,
            # Builds only for Apple platforms (through the build test below).
            tags = tags + ["manual"],
            deps = [_IOS_SDK] + ios_deps,
            **kwargs
        )
        ios_build_test(
            name = name + "_ios_build_test",
            minimum_os_version = "16.0",
            tags = tags,
            targets = [":" + name + "_ios"],
        )
