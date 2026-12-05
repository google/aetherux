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

"""Tests for stage_native_sdk.py.

The last test merges the real iOS SDK sources with the core's generated
bindings, as the React Native pod does, so a type added on both sides fails
here rather than in a CocoaPods build.
"""

import importlib.util
import os
import re
import unittest

_SCRIPT = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "stage_native_sdk.py"
)
_SPEC = importlib.util.spec_from_file_location("stage_native_sdk", _SCRIPT)
stage_native_sdk = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(stage_native_sdk)


class GuardModuleImportsTest(unittest.TestCase):

  def test_wraps_bare_core_imports(self):
    source = (
        "import Foundation\nimport aether_client_core_shared\nimport SwiftUI\n"
    )
    self.assertEqual(
        stage_native_sdk.guard_module_imports(source),
        "import Foundation\n"
        "#if canImport(aether_client_core_shared)\n"
        "  import aether_client_core_shared\n"
        "#endif\n"
        "import SwiftUI\n",
    )

  def test_keeps_indentation(self):
    source = "#if os(iOS)\n  import aether_client_core_sharedFFI\n#endif\n"
    self.assertEqual(
        stage_native_sdk.guard_module_imports(source),
        "#if os(iOS)\n"
        "  #if canImport(aether_client_core_sharedFFI)\n"
        "    import aether_client_core_sharedFFI\n"
        "  #endif\n"
        "#endif\n",
    )

  def test_leaves_other_imports_alone(self):
    source = (
        "import aether_client_core_shared_extras\n"
        "@testable import aether_client_core_shared\n"
        "import Foundation\n"
    )
    self.assertEqual(stage_native_sdk.guard_module_imports(source), source)


class MergeTest(unittest.TestCase):

  def test_top_level_types(self):
    source = (
        "public final class A {}\n"
        "@MainActor\n"
        "struct B {}\n"
        "@objc(C) public class C: NSObject {}\n"
        "  struct Nested {}\n"
        "public typealias D = Int\n"
    )
    self.assertEqual(
        stage_native_sdk.top_level_types(source), {"A", "B", "C", "D"}
    )

  def test_drops_reexports_of_core_types(self):
    source = (
        "import Foundation\npublic typealias StateWriteSource ="
        " aether_client_core_shared.StateWriteSource\npublic typealias Other ="
        " Int\n"
    )
    self.assertEqual(
        stage_native_sdk.merge_sdk_source(source),
        "import Foundation\npublic typealias Other = Int\n",
    )

  def test_renames_core_types_the_sdk_declares(self):
    core = (
        "open class Router: RouterProtocol {}\n"
        "func lift() -> Router { Router() }\n"
        "public func FfiConverterTypeRouter_lift() {}\n"
        "public enum StateWriteSource {}\n"
    )
    merged = stage_native_sdk.merge_core_source(core, {"Router", "Theme"})
    self.assertEqual(
        merged,
        "open class CoreRouter: RouterProtocol {}\n"
        "func lift() -> CoreRouter { CoreRouter() }\n"
        "public func FfiConverterTypeRouter_lift() {}\n"
        "public enum StateWriteSource {}\n",
    )


class BuildCommandTest(unittest.TestCase):

  def test_android_build_uses_opt_and_lean_variant(self):
    self.assertEqual(
        stage_native_sdk.android_build_cmd("bazel", lean=False),
        [
            "bazel",
            "build",
            "-c",
            "opt",
            "--config=android_arm64",
            "//client/core/android:aether_client_core_shared",
        ],
    )
    self.assertEqual(
        stage_native_sdk.android_build_cmd("bazel", lean=True),
        [
            "bazel",
            "build",
            "-c",
            "opt",
            "--config=android_arm64",
            "//client/core/android:aether_client_core_shared_lean",
        ],
    )

  def test_ios_build_uses_opt_and_lean_variant(self):
    self.assertEqual(
        stage_native_sdk.ios_build_cmd(
            "bazel", "--config=ios_arm64", lean=True
        ),
        [
            "bazel",
            "build",
            "-c",
            "opt",
            "--config=ios_arm64",
            "//client/core/ios:aether_client_core_archive_lean",
            "//client/core/ios:aether_client_swift_bindings_lean",
        ],
    )


def _find_runfile(suffix: str) -> str:
  root = os.environ.get("TEST_SRCDIR", "")
  for dirpath, _, filenames in os.walk(root):
    for fname in filenames:
      path = os.path.join(dirpath, fname)
      if path.endswith(suffix):
        return path
  raise FileNotFoundError(suffix)


class RealSourcesTest(unittest.TestCase):

  def test_sdk_and_core_bindings_merge_into_one_module(self):
    sdk_dir = os.path.dirname(
        _find_runfile("client/ios/swiftui/sdk/AetherHost.swift")
    )
    core_file = _find_runfile(
        "client/core/ios/aether_client_swift_bindings/aether_client_core_shared.swift"
    )
    sdk_files = stage_native_sdk.read_swift_dir(sdk_dir)
    generated = os.path.dirname(
        _find_runfile("client/ios/swiftui/sdk/UpbNode.swift")
    )
    sdk_files.update(stage_native_sdk.read_swift_dir(generated))
    with open(core_file, encoding="utf-8") as f:
      core_files = {"aether_client_core_shared.swift": f.read()}

    merged = stage_native_sdk.merge_module_sources(sdk_files, core_files)

    sdk_types = set()
    core_types = set()
    for path, text in merged.items():
      types = stage_native_sdk.top_level_types(text)
      if path.startswith("AetherUXSdk"):
        sdk_types |= types
      else:
        core_types |= types
    self.assertEqual(sdk_types & core_types, set())

    qualified = re.compile(r"\baether_client_core_shared(FFI)?\.\w")
    for path, text in merged.items():
      for number, line in enumerate(text.splitlines(), 1):
        code = line.split("//", 1)[0]
        self.assertIsNone(
            qualified.search(code),
            f"{path}:{number} names the core module, which the pod doesn't"
            f" have: {line}",
        )


if __name__ == "__main__":
  unittest.main()
