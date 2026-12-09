#!/usr/bin/env python3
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

"""Which files `tools/check_dart_format.py` formats, and how."""

import importlib.util
import os
import tempfile
import unittest

_TOOLS_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def _load(name):
  spec = importlib.util.spec_from_file_location(
      name, os.path.join(_TOOLS_DIR, f"{name}.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/{name}.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


check_dart_format = _load("check_dart_format")


class SelectDartFilesTest(unittest.TestCase):

  def test_keeps_existing_dart_files_sorted(self):
    with tempfile.TemporaryDirectory() as root:
      for rel in ("pkg/lib/b.dart", "a.dart", "pkg/pubspec.yaml", "c.dart.txt"):
        os.makedirs(os.path.join(root, os.path.dirname(rel)), exist_ok=True)
        with open(os.path.join(root, rel), "w") as f:
          f.write("")
      listed = [
          "pkg/lib/b.dart",
          "pkg/pubspec.yaml",
          "c.dart.txt",
          "a.dart",
          "deleted.dart",
      ]
      self.assertEqual(
          check_dart_format.select_dart_files(listed, root),
          ["a.dart", "pkg/lib/b.dart"],
      )


class DartFormatCommandTest(unittest.TestCase):

  def test_check_and_fix_both_use_the_latest_language_version(self):
    self.assertEqual(
        check_dart_format.dart_format_command("dart", fix=False),
        [
            "dart",
            "format",
            "--language-version=latest",
            "--output=none",
            "--set-exit-if-changed",
        ],
    )
    self.assertEqual(
        check_dart_format.dart_format_command("dart", fix=True),
        ["dart", "format", "--language-version=latest"],
    )


if __name__ == "__main__":
  unittest.main()
