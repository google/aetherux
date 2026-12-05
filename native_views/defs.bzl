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

load("//build_defs:android.bzl", "android_library")
load("//build_defs:apple.bzl", "ios_build_test", "swift_library")
load("//build_defs:rust.bzl", "rust_library")
load(":providers.bzl", "AetherNativeViewVendorInfo")

_ANDROID_SDK = "//client/android/compose:aether_client_android_sdk"
_IOS_SDK = "//client/ios/swiftui:aether_client_ios_sdk_lib"
_AOT_API = "//native_views/aot_api:aether_native_view_aot"

def aether_native_view(
        name,
        package_dir,
        android_srcs = [],
        android_deps = [],
        android_assets = [],
        android_assets_dir = None,
        android_manifest = None,
        ios_srcs = [],
        ios_deps = [],
        ios_data = [],
        ios_module_aliases = {},
        package_name = "",
        web_vendor = {},
        **kwargs):
    """Declares a native view package's targets.

    Produces `:<name>_manifest` and `:<name>_web` (filegroups), plus
    `:<name>_android` (android_library on the Android SDK) and `:<name>_ios`
    (swift_library on the iOS SDK, which the sources import as `AetherUXSdk`)
    when the package has sources for that platform. The manifest stays the
    source of truth for apps; these targets let Bazel build and depend on a
    package directly.

    Args:
      name: Target name prefix.
      package_dir: The package directory, relative to this BUILD file.
      android_srcs: Kotlin sources (the manifest's `android.sources`).
      android_deps: The manifest's `android.bazel_deps`.
      ios_srcs: Swift sources (the manifest's `ios.sources`).
      ios_deps: The manifest's `ios.bazel_deps`.
      ios_module_aliases: `-module-alias` pairs (`{"ThreeLiveRuntime": "<module>"}`)
        for dependencies outside the project whose Swift module names their own
        build derives.
      package_name: The manifest's `name` (`@aether/three-live`); required with
        `web_vendor`.
      web_vendor: The manifest's `web.vendor` files Bazel builds: staged path ->
        single-file target. Produces `:<name>_web_vendor`, which
        `aether_app_dist` stages ahead of the manifest's candidate paths.
      **kwargs: Passed to every target (e.g. `tags`).
    """
    if web_vendor:
        if not package_name:
            fail("aether_native_view(%s): web_vendor needs package_name" % name)
        aether_native_view_vendor(
            name = name + "_web_vendor",
            package = package_name,
            files = {label: staged for staged, label in web_vendor.items()},
            **kwargs
        )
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
        android_kwargs = dict(kwargs)
        if android_assets:
            android_kwargs["assets"] = android_assets
            android_kwargs["assets_dir"] = android_assets_dir
        if android_manifest:
            android_kwargs["manifest"] = android_manifest
        android_library(
            name = name + "_android",
            srcs = android_srcs,
            deps = [_ANDROID_SDK] + android_deps,
            **android_kwargs
        )
    if ios_srcs:
        copts = []
        for alias, module in sorted(ios_module_aliases.items()):
            copts += ["-module-alias", alias + "=" + module]
        tags = kwargs.pop("tags", [])
        swift_library(
            name = name + "_ios",
            srcs = ios_srcs,
            copts = copts,
            data = ios_data,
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

def _aether_native_view_vendor_impl(ctx):
    files = {}
    for target, staged in ctx.attr.files.items():
        outs = target.files.to_list()
        if len(outs) != 1:
            fail("%s: web_vendor %s must be a single file, got %d" % (ctx.label, staged, len(outs)))
        files[staged] = outs[0]
    return [
        DefaultInfo(files = depset(files.values())),
        AetherNativeViewVendorInfo(packages = {ctx.attr.package: files}),
    ]

aether_native_view_vendor = rule(
    implementation = _aether_native_view_vendor_impl,
    attrs = {
        "package": attr.string(mandatory = True, doc = "The manifest's `name`."),
        "files": attr.label_keyed_string_dict(
            allow_files = True,
            doc = "Single-file target -> staged path (the manifest's `web.vendor` key).",
        ),
    },
    doc = "A native view package's `web.vendor` files, built by Bazel (AetherNativeViewVendorInfo).",
)

def _aether_native_view_vendor_set_impl(ctx):
    packages = {}
    files = []
    for dep in ctx.attr.deps:
        for package, staged in dep[AetherNativeViewVendorInfo].packages.items():
            if package in packages:
                fail("%s: %s's web.vendor files are listed twice" % (ctx.label, package))
            packages[package] = staged
            files.extend(staged.values())
    return [
        DefaultInfo(files = depset(files)),
        AetherNativeViewVendorInfo(packages = packages),
    ]

aether_native_view_vendor_set = rule(
    implementation = _aether_native_view_vendor_set_impl,
    attrs = {
        "deps": attr.label_list(
            providers = [AetherNativeViewVendorInfo],
            doc = "`:<name>_web_vendor` targets (or other sets) to merge.",
        ),
    },
    doc = "Several packages' Bazel-built `web.vendor` files as one target, so " +
          "`aether_app_dist` names no package.",
)

def aether_native_view_aot_registry(name, crates, **kwargs):
    """The packages' ahead-of-time compilers as one Rust crate (README.md §8.3).

    Generates `lookup(package) -> Option<&'static dyn NativeViewAot>` over
    `crates`, so Aether's compilers depend on this target and name no package.

    Args:
      name: The crate's target name.
      crates: Package name (`@scope/name`, the manifest's `name`) -> the
        `rust_library` of its `aot/` crate, which exports `pub static AOT`.
      **kwargs: Passed to the `rust_library`.
    """
    arms = []
    names = []
    for package, label in sorted(crates.items()):
        crate = label.split(":")[-1] if ":" in label else label.split("/")[-1]
        arms.append('        "%s" => Some(&::%s::AOT),' % (package, crate))
        names.append('    "%s",' % package)
    content = "\n".join([
        "// Generated by aether_native_view_aot_registry (native_views/defs.bzl).",
        "",
        "//! The native view packages' ahead-of-time compilers, by package name.",
        "",
        "pub use aether_native_view_aot::*;",
        "",
        "/// The ahead-of-time compiler of `package` (`@scope/name`), when linked.",
        "pub fn lookup(package: &str) -> Option<&'static dyn NativeViewAot> {",
        "    match package {",
    ] + arms + [
        "        _ => None,",
        "    }",
        "}",
        "",
        "/// Every package with a linked compiler.",
        "pub const PACKAGES: &[&str] = &[",
    ] + names + [
        "];",
        "",
    ])
    native.genrule(
        name = name + "_rs",
        outs = [name + ".rs"],
        cmd = "cat > $@ << 'AETHER_AOT_EOF'\n" + content + "AETHER_AOT_EOF",
    )
    rust_library(
        name = name,
        srcs = [":" + name + "_rs"],
        crate_root = ":" + name + "_rs",
        edition = "2021",
        deps = [_AOT_API] + sorted(crates.values()),
        **kwargs
    )
