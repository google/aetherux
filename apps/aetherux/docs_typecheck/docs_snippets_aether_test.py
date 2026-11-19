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

"""Compiles every docs snippet with its dialect's Aether compiler.

The type-check targets prove a snippet is real Compose / SwiftUI / Flutter;
this proves Aether accepts it. Each snippet is wrapped into a standalone screen
(`docs_snippets.py --aether`) and compiled; a failure names the docs page and
line.
"""

import glob
import importlib
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
ds = importlib.import_module("docs_snippets")

_ROOT = "aether_ux"


def _runfile(rel):
  base = os.path.join(
      os.environ.get("TEST_SRCDIR", ""), os.environ.get("TEST_WORKSPACE", "")
  )
  return os.path.join(base, rel)


_COMPILERS = {
    "kotlin": (
        _ROOT + "/compilers/compose/kotlin_compiler",
        lambda src, out: [src, out],
    ),
    "swift": (
        _ROOT + "/compilers/swiftui/swift_compiler",
        lambda src, out: [src, out],
    ),
    "jsx": (
        _ROOT + "/compilers/jsx/aether_compiler_cli",
        lambda src, out: ["--input", src, "--output", out],
    ),
    "dart": (
        _ROOT + "/compilers/flutter/dartc",
        lambda src, out: [src, out],
    ),
}


class DocsSnippetsAetherTest(unittest.TestCase):

  def _check(self, lang):
    docs = sorted(
        glob.glob(
            _runfile(_ROOT + "/apps/aetherux/src/docs/**/*.md"), recursive=True
        )
    )
    self.assertTrue(docs, "no docs in runfiles")
    exe, argv = _COMPILERS[lang]
    exe = _runfile(exe)
    failures = []
    snippets = ds.select(ds.extract(lang, docs), host=False)
    out_dir = tempfile.mkdtemp(dir=os.environ.get("TEST_TMPDIR"))
    for name, text in ds.aether_sources(lang, snippets):
      src = os.path.join(out_dir, name)
      with open(src, "w", encoding="utf-8") as f:
        f.write(text)
      run = subprocess.run(
          [exe] + argv(src, src + ".pb"),
          capture_output=True,
          text=True,
          env={**os.environ, "AETHER_ROOT": _runfile(_ROOT)},
          check=False,
      )
      if run.returncode:
        errors = [
            l for l in (run.stdout + run.stderr).splitlines() if "AE" in l
        ]
        failures.append(
            text.split("\n", 1)[0] + "\n    " + "\n    ".join(errors[:6])
        )
    self.assertFalse(
        failures,
        f"{len(failures)} {lang} docs snippet(s) do not compile with Aether:\n"
        + "\n".join(failures),
    )

  def test_compose_snippets(self):
    self._check("kotlin")

  def test_swiftui_snippets(self):
    self._check("swift")

  def test_jsx_snippets(self):
    self._check("jsx")

  def test_flutter_snippets(self):
    self._check("dart")


if __name__ == "__main__":
  unittest.main()
