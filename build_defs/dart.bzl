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

"""Dart and Flutter rules: sources as file groups.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). The open-source build analyzes and tests
Dart with the Flutter SDK (`flutter analyze`, `flutter test`; see
.github/workflows/ci.yml); these targets collect the sources so dependents
build.
"""

def dart_library(name, srcs = [], deps = [], data = [], testonly = None, visibility = None, tags = None, **_kwargs):
    """A Dart library's sources.

    Args:
      name: The target name.
      srcs: Dart sources.
      deps: Libraries the sources use.
      data: Runtime files.
      testonly: Whether only tests may use it.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Compiler settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = srcs + deps + data,
        testonly = testonly,
        visibility = visibility,
        tags = tags,
    )

def dart_native_asset(name, deps = [], testonly = None, visibility = None, tags = None, **_kwargs):
    """A native library Dart code loads through FFI.

    Args:
      name: The target name.
      deps: The native libraries.
      testonly: Whether only tests may use it.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Asset settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = deps,
        testonly = testonly,
        visibility = visibility,
        tags = tags,
    )

def dart_vm_test(name, srcs = [], deps = [], data = [], visibility = None, tags = None, **_kwargs):
    """A Dart VM test's sources (run with `flutter test` / `dart test`).

    Args:
      name: The target name.
      srcs: Test sources.
      deps: Libraries the test uses.
      data: Runtime files.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Test settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = srcs + deps + data,
        testonly = True,
        visibility = visibility,
        tags = tags,
    )

def dart_package(**_kwargs):
    """The package's settings; `pubspec.yaml` states them here."""
    pass

def flutter_test_suite(name, srcs = [], deps = [], data = [], visibility = None, tags = None, **_kwargs):
    """Flutter tests' sources (run with `flutter test`).

    Args:
      name: The target name.
      srcs: Test sources.
      deps: Libraries the tests use.
      data: Runtime files.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Test settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = srcs + deps + data,
        testonly = True,
        visibility = visibility,
        tags = tags,
    )

# The published packages (`pubspec.yaml` names), by folder.
_PUBLISHED_PACKAGES = {
    "client/flutter/devtools": "aether_flutter_devtools",
    "client/flutter/harness": "aether_app_bundle",
    "client/flutter/sdk": "aether_flutter",
}

def dart_package_uri(label):
    """The `package:` URI prefix of the Dart package in a BUILD package.

    The published packages have their `pubspec.yaml` names; other folders are
    named `aether_ux.<folder>` (the monorepo names packages after folders).

    Args:
      label: The BUILD package, as an absolute label (`//a/b/c`).

    Returns:
      The URI prefix, without the trailing `/` (`package:aether_flutter`).
    """
    package = label.removeprefix("//").partition(":")[0]
    return "package:" + _PUBLISHED_PACKAGES.get(package, "aether_ux." + package.replace("/", "."))
