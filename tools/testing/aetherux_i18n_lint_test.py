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

"""Gates the reference app's message catalogs with `aether i18n lint --strict`.

Runs the `aether_i18n` binary against `apps/aetherux` exactly as
`bin/aether i18n lint --strict --skip-literal-check` would: every locale in
`i18n.supported_locales` must carry every key the sources reference, with
matching placeholders and valid CLDR plural categories, and no catalog key may
go unused. Hardcoded attribute literals are skipped because the tutorial routes
predate `t()` and adopt it incrementally; the showcase route is checked for
them separately below.
"""

import os
import subprocess
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))
_APP_DIR = os.path.join(_PROJECT_ROOT, "apps", "aetherux")
_SHOWCASE = os.path.join(_APP_DIR, "src", "jsx", "17_i18n.tsx")


def _i18n_binary() -> str:
  for candidate in (
      os.path.join(_PROJECT_ROOT, "tools", "aether_i18n"),
      os.path.join(_THIS_DIR, "..", "aether_i18n"),
  ):
    if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
      return candidate
  raise AssertionError(
      "aether_i18n binary not found in runfiles; is //tools:aether_i18n a"
      " data dependency?"
  )


def _lint(*extra: str) -> subprocess.CompletedProcess[str]:
  return subprocess.run(
      [_i18n_binary(), "lint", "--strict", "--app-dir", _APP_DIR, *extra],
      capture_output=True,
      text=True,
      check=False,
  )


class AetheruxI18nLintTest(unittest.TestCase):

  def test_catalogs_are_complete_and_consistent(self):
    self.assertTrue(
        os.path.isdir(os.path.join(_APP_DIR, "locales")),
        "apps/aetherux/locales must be in runfiles",
    )
    result = _lint("--skip-literal-check")
    self.assertIn("JSX/TSX", result.stdout, result.stdout + result.stderr)
    self.assertEqual(
        result.returncode,
        0,
        "aether i18n lint --strict failed for apps/aetherux; fix the catalogs"
        " under apps/aetherux/locales:\n"
        + result.stdout
        + result.stderr,
    )

  def test_showcase_route_has_no_hardcoded_attribute_literals(self):
    self.assertTrue(os.path.isfile(_SHOWCASE), _SHOWCASE)
    result = _lint("--src", _SHOWCASE)
    literal_findings = [
        line
        for line in (result.stdout + result.stderr).splitlines()
        if "hardcoded literal" in line
    ]
    self.assertEqual(literal_findings, [], "\n".join(literal_findings))


if __name__ == "__main__":
  unittest.main()
