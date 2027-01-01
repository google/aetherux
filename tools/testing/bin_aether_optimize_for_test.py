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

"""Tests for `aether build --optimize-for`, with stand-ins for Bazel and the bundler."""

import os
import shutil
import subprocess
import tempfile
import unittest

_REPO_ROOT = os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
_BIN_AETHER = os.path.join(_REPO_ROOT, "bin", "aether")

# Records its arguments and creates the files that the real build would.
_BAZEL = """#!/bin/sh
echo "$@" >> "$AETHER_ROOT/bazel.log"
for target in "$@"; do
  case "$target" in //client/core/*) ;; *) continue ;; esac
  d="${target#//client/core/}"
  d="${d%%:*}"
  mkdir -p "$AETHER_OUT_ROOT/client/core/$d"
  for f in libaether_client_core_shared.so libaether_client_core_shared.a \\
    aether_client_core_shared.swift libaether_client_core_flutter_shared.so \\
    libaether_client_core_flutter_shared.dylib; do
    touch "$AETHER_OUT_ROOT/client/core/$d/$f"
  done
done
"""


def _write_exe(path: str, content: str) -> None:
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    f.write(content)
  os.chmod(path, 0o755)


class BinAetherOptimizeForTest(unittest.TestCase):

  def setUp(self) -> None:
    super().setUp()
    tmp = tempfile.TemporaryDirectory()
    self.addCleanup(tmp.cleanup)
    self.root = os.path.realpath(tmp.name)
    self.out = os.path.join(self.root, "out")
    os.makedirs(os.path.join(self.root, "bin"))
    shutil.copyfile(_BIN_AETHER, os.path.join(self.root, "bin", "aether"))
    os.chmod(os.path.join(self.root, "bin", "aether"), 0o755)
    _write_exe(os.path.join(self.root, "fake", "bazelisk"), _BAZEL)
    _write_exe(
        os.path.join(self.out, "tools", "aether_bundler"),
        '#!/bin/sh\necho "$@" >> "$AETHER_ROOT/bundler.log"\n',
    )

  def _build(self, *args: str) -> subprocess.CompletedProcess[str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("AETHER_")}
    env["AETHER_ROOT"] = self.root
    env["AETHER_OUT_ROOT"] = self.out
    env["PATH"] = os.path.join(self.root, "fake") + os.pathsep + env["PATH"]
    return subprocess.run(
        [os.path.join(self.root, "bin", "aether"), "build", *args],
        cwd=self.root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

  def _log(self, name: str) -> list[str]:
    path = os.path.join(self.root, name)
    if not os.path.exists(path):
      return []
    with open(path, encoding="utf-8") as f:
      return f.read().splitlines()

  def _choices(self) -> list[str]:
    """What each Bazel build of a core library was for."""
    flag = "--//build_defs:optimize_for="
    return [
        arg[len(flag) :]
        for line in self._log("bazel.log")
        for arg in line.split()
        if arg.startswith(flag)
    ]

  def test_builds_again_only_when_the_choice_changes(self) -> None:
    for platform in ("android", "ios", "macos", "flutter"):
      with self.subTest(platform=platform):
        before = len(self._choices())
        for args in ([], [], ["--optimize-for", "size"], ["--optimize-for=size"], []):
          res = self._build("--platform", platform, *args)
          self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertEqual(self._choices()[before:], ["speed", "size", "speed"])

  def test_the_bundler_does_not_get_the_option(self) -> None:
    res = self._build("--platform", "flutter", "--optimize-for", "size")
    self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
    self.assertTrue(self._log("bundler.log"))
    self.assertNotIn("size", " ".join(self._log("bundler.log")))

  def test_rejects_other_values(self) -> None:
    for args in (["--optimize-for", "fun"], ["--optimize-for"]):
      res = self._build("--platform", "ios", *args)
      self.assertNotEqual(res.returncode, 0)
      self.assertIn("--optimize-for must be", res.stdout)
    self.assertEqual(self._log("bazel.log"), [])


if __name__ == "__main__":
  unittest.main()
