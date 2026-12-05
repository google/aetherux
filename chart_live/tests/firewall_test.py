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

"""chart_live depends on nothing outside chart_live/ but third-party code.

chart_live will move to its own repository. Every target the build graph
reaches from it must be in chart_live/ itself, an external dependency (the
project's //deps aliases and what they resolve to), or a toolchain or license
target, so the move needs no dependency changes.
"""

import os
import unittest


def _labels() -> list[str]:
  with open(os.environ["CHART_LIVE_DEPS"], encoding="utf-8") as handle:
    return [line.strip() for line in handle if line.strip()]


def _allowed(label: str, package: str) -> bool:
  # Third-party, toolchain and license packages, as the build names them.
  external = os.environ["CHART_LIVE_EXTERNAL_PREFIXES"].split(",")
  return (
      label.startswith(f"//{package}/")
      or label.startswith(f"//{package}:")
      or any(label.startswith(prefix) for prefix in external if prefix)
  )


class FirewallTest(unittest.TestCase):

  def test_query_saw_the_compiler(self):
    package = os.environ["CHART_LIVE_PACKAGE"]
    labels = _labels()
    self.assertIn(
        f"//{package}/crates/mermaid-compiler:mermaid_live_compiler",
        labels,
    )
    self.assertIn(
        f"//{package}/crates/d3-live:d3_live",
        labels,
    )

  def test_chart_live_depends_only_on_itself_and_third_party(self):
    package = os.environ["CHART_LIVE_PACKAGE"]
    leaks = [label for label in _labels() if not _allowed(label, package)]
    self.assertEqual(
        leaks,
        [],
        "chart_live must not depend on anything outside chart_live/ except"
        " third-party code (it moves to its own repository):\n"
        + "\n".join(leaks),
    )


if __name__ == "__main__":
  unittest.main()
