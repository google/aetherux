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

"""`dialects.bzl` names exactly the Flutter stubs the packages ship."""

import glob
import os
import sys
import unittest

_NATIVE_VIEWS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_LISTED = []


class DialectStubsTest(unittest.TestCase):

  def test_flutter_dialect_libraries_match_the_stub_files(self):
    pattern = os.path.join(_NATIVE_VIEWS, "*", "dialects", "*.dart")
    shipped = sorted(
        os.path.relpath(p, _NATIVE_VIEWS).replace(os.sep, "/")
        for p in glob.glob(pattern)
    )
    self.assertTrue(shipped, "no Flutter stubs found")
    self.assertEqual(
        sorted(_LISTED),
        shipped,
        "native_views/dialects.bzl FLUTTER_DIALECT_LIBRARIES must list every"
        " <pkg>/dialects/<library>.dart",
    )


if __name__ == "__main__":
  _LISTED.extend(sys.argv[1:])
  del sys.argv[1:]
  unittest.main()
