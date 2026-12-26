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

"""Android and Kotlin rules: rules_android, with Kotlin sources through rules_kotlin.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). Android targets build where the Android
SDK is installed (`ANDROID_HOME`) and are skipped elsewhere.
"""

load("@rules_android//rules:rules.bzl", _android_binary = "android_binary", _android_library = "android_library", _android_local_test = "android_local_test")
load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
load("@rules_kotlin//kotlin:jvm.bzl", _kt_jvm_library = "kt_jvm_library")

ANDROID_ONLY = select({
    "@androidsdk//:has_androidsdk": [],
    "//conditions:default": ["@platforms//:incompatible"],
})

_COMPOSE_PLUGIN = Label("//build_defs:compose_compiler_plugin")

# Monorepo attributes with no rules_android equivalent.
_UNSUPPORTED = [
    "constraints",
    "disable_lint_checks",
]

_APPFUNCTIONS_COMPILER = "//deps/java:androidx_appfunctions_compiler"
_APPFUNCTIONS_KSP = Label("//build_defs:appfunctions_compiler")

# The module the project's Kotlin libraries share, so that tests can use the
# `internal` declarations of the libraries they test (as `associates`).
KOTLIN_MODULE = "aetherux"

def _java_package():
    path = native.package_name().replace("/", ".").replace("-", "_")
    return "com.google.aetherux." + path if path else "com.google.aetherux"

def _drop_unsupported(kwargs):
    for attr in _UNSUPPORTED:
        kwargs.pop(attr, None)

def _uses_compose(deps):
    return [d for d in deps if type(d) == "string" and "compose" in d]

def _is_native(dep):
    # The C ABI libraries the Kotlin sources load (`cc_library` targets named `*_cc`).
    return type(dep) == "string" and dep.endswith("_cc")

def _is_project_kotlin(dep):
    return (type(dep) == "string" and not _is_native(dep) and not dep.startswith("@") and
            not dep.startswith("//deps/"))

def _kotlin_label(dep):
    """The Kotlin library of a project library (`<name>_kt`)."""
    if ":" not in dep:
        dep = dep + ":" + dep.rsplit("/", 1)[-1]
    return dep + "_kt"

def android_library(name, srcs = [], deps = [], custom_package = None, plugins = [], exports = [], **kwargs):
    """An Android library; Kotlin (and Java) sources compile with rules_kotlin.

    The sources compile in `<name>_kt` (a kt_android_library), which `<name>`
    (a rules_android android_library) exports along with the library's native
    (`*_cc`) dependencies, which rules_kotlin's libraries don't take. Test
    libraries see the `internal` declarations of the project libraries they
    depend on.

    Args:
      name: The target name.
      srcs: Kotlin and Java sources.
      deps: Libraries the sources use.
      custom_package: The Java package of the resources.
      plugins: Kotlin compiler plugins.
      exports: Libraries dependents also get.
      **kwargs: Passed to the rules.
    """
    _drop_unsupported(kwargs)
    kwargs.setdefault("target_compatible_with", ANDROID_ONLY)
    package = custom_package or _java_package()
    if not srcs:
        # A library without sources re-exports its dependencies.
        _android_library(name = name, exports = exports + deps, custom_package = package, **kwargs)
        return
    if _APPFUNCTIONS_COMPILER in deps:
        plugins = plugins + [_APPFUNCTIONS_KSP]
    if _uses_compose(deps):
        plugins = plugins + [_COMPOSE_PLUGIN]
    native_deps = [d for d in deps if _is_native(d)]
    java = [d for d in deps if not _is_native(d)]

    # Like the monorepo's Kotlin rules, libraries see the `internal`
    # declarations of the libraries in their package, and tests those of all
    # the project libraries they depend on.
    friend = (lambda d: _is_project_kotlin(d)) if kwargs.get("testonly") else (lambda d: type(d) == "string" and d.startswith(":") and not _is_native(d))
    associates = [_kotlin_label(d) for d in java if friend(d)]
    module = {"module_name": KOTLIN_MODULE}
    if associates:
        java = [d for d in java if not friend(d)]
        module = {"associates": associates}
    visibility = kwargs.pop("visibility", None)

    # Assets, manifest, resources, baseline profiles, and ProGuard rules go on
    # the rules_android library that exports the Kotlin one: rules_kotlin's
    # kt_android_library doesn't forward them to consuming apps and tests.
    android_attrs = {
        attr: kwargs.pop(attr)
        for attr in ("assets", "assets_dir", "exports_manifest", "manifest", "resource_files", "baseline_profiles", "proguard_specs")
        if attr in kwargs
    }
    kt_android_library(
        name = name + "_kt",
        srcs = srcs,
        deps = java,
        exports = exports,
        custom_package = package,
        plugins = plugins,
        visibility = visibility,
        **(kwargs | module)
    )

    # rules_android libraries with dependencies need sources: an empty one.
    native.genrule(
        name = name + "_native_src",
        outs = [name + "_native/NativeDeps.java"],
        cmd = "echo '// Native dependencies of " + name + ".' > $@",
        visibility = ["//visibility:private"],
        testonly = kwargs.get("testonly"),
    )

    # The library depends on everything the Kotlin one does too, so the
    # resources, manifest, and assets of the Android libraries below reach apps
    # and tests.
    _android_library(
        name = name,
        srcs = [":" + name + "_native_src"],
        deps = deps,
        exports = [":" + name + "_kt"],
        custom_package = package,
        visibility = visibility,
        **(kwargs | android_attrs)
    )

def android_local_test(name, deps = [], custom_package = None, **kwargs):
    """A Robolectric test of Android libraries, on the JVM.

    Args:
      name: The target name.
      deps: The test's libraries.
      custom_package: The Java package of the test's resources.
      **kwargs: Passed to the rule.
    """
    _drop_unsupported(kwargs)
    kwargs.setdefault("target_compatible_with", ANDROID_ONLY)
    _android_local_test(
        name = name,
        deps = deps + [
            "@robolectric//bazel:android-all",
            "@maven//:org_robolectric_robolectric",
        ],
        custom_package = custom_package or _java_package(),
        **kwargs
    )

def android_binary(name, custom_package = None, tags = [], **kwargs):
    """An Android app, built on request (`manual`).

    The project's apps are on-device test and benchmark apps; rules_android
    doesn't dex rules_kotlin's libraries into apps yet, so `//...` leaves them
    out. The Gradle build (build.gradle.kts) builds the SDK and harness apps.

    Args:
      name: The target name.
      custom_package: The Java package of the app's resources.
      tags: Tags for the target.
      **kwargs: Passed to the rule.
    """
    _drop_unsupported(kwargs)
    kwargs.setdefault("target_compatible_with", ANDROID_ONLY)
    tags = tags + ["manual"]
    _android_binary(
        name = name,
        custom_package = custom_package or _java_package(),
        tags = tags,
        **kwargs
    )

def android_instrumentation_test(name, test_app = None, support_apps = [], tags = [], **_kwargs):
    """An on-device test: builds its apps; run it on a device with `adb`.

    rules_android has no device test runner, so this builds what the test
    installs.

    Args:
      name: The target name.
      test_app: The test app.
      support_apps: Apps the test installs too.
      tags: Tags for the target.
      **_kwargs: The device and runner settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = [test_app] + support_apps,
        testonly = True,
        tags = tags + ["manual"],
        target_compatible_with = ANDROID_ONLY,
    )

def kt_jvm_library(name, constraints = None, **kwargs):
    """`kt_jvm_library` in the project's Kotlin module (see android_library).

    Args:
      name: The target name.
      constraints: The monorepo's, and not needed here.
      **kwargs: Passed to the rule.
    """
    _ = (constraints,)  # Accepted for the monorepo signature; unused here.
    _kt_jvm_library(name = name, module_name = KOTLIN_MODULE, **kwargs)
    native.alias(name = name + "_kt", actual = name, visibility = kwargs.get("visibility"))

def shared_lab_android_device(name, visibility = None, **_kwargs):
    """A device-lab device: the open-source build runs on-device tests locally.

    Args:
      name: The target name.
      visibility: The target's visibility.
      **_kwargs: The device's settings, not used here.
    """
    native.filegroup(name = name, visibility = visibility)
