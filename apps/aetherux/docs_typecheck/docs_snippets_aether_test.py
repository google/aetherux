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

_DOCS = "apps/aetherux/src/docs"


def _test_package_runfile(rel):
  """`rel` under the nearest ancestor of the test's package that has it.

  For runfiles trees without a manifest (e.g. remote execution): the project
  root is the test package itself or one of its ancestors.
  """
  workspace = os.path.join(
      os.environ.get("TEST_SRCDIR", ""), os.environ.get("TEST_WORKSPACE", "")
  )
  package = os.environ.get("TEST_TARGET", "").lstrip("/").split(":")[0]
  parts = package.split("/") if package else []
  for i in range(len(parts), 0, -1):
    candidate = os.path.join(workspace, *parts[:i], rel)
    if os.path.exists(candidate):
      return candidate
  return None


def _runfile(rel):
  """Resolves project-relative `rel` (a file or directory) in the runfiles."""
  srcdir = os.environ.get("TEST_SRCDIR", "")
  path = os.path.join(srcdir, os.environ.get("TEST_WORKSPACE", ""), rel)
  if os.path.exists(path):
    return path
  manifest = os.path.join(os.environ.get("RUNFILES_DIR", ""), "MANIFEST")
  if not os.path.isfile(manifest):
    manifest = os.path.join(srcdir, "MANIFEST")
  if not os.path.isfile(manifest):
    return _test_package_runfile(rel) or path
  with open(manifest, encoding="utf-8") as f:
    for line in f:
      fields = line.rstrip("\n").split(" ", 1)
      key = fields[0]
      if key == rel or key.endswith("/" + rel):
        if os.path.exists(os.path.join(srcdir, key)) or len(fields) < 2:
          return os.path.join(srcdir, key)
        return fields[1]
      i = key.find("/" + rel + "/")
      if i >= 0:
        return os.path.join(srcdir, key[: i + 1 + len(rel)])
  return _test_package_runfile(rel) or path


def _project_root():
  """The project root in the runfiles, found via the docs directory."""
  return _runfile(_DOCS)[: -len(_DOCS)].rstrip("/")


_COMPILERS = {
    "kotlin": (
        "compilers/compose/kotlin_compiler",
        lambda src, out: [src, out],
    ),
    "swift": (
        "compilers/swiftui/swift_compiler",
        lambda src, out: [src, out],
    ),
    "jsx": (
        "compilers/jsx/aether_compiler_cli",
        lambda src, out: ["--input", src, "--output", out],
    ),
    "dart": (
        "compilers/flutter/dartc",
        lambda src, out: [src, out],
    ),
}


class DocsSnippetsAetherTest(unittest.TestCase):

  def _check(self, lang):
    docs = sorted(
        glob.glob(os.path.join(_runfile(_DOCS), "**/*.md"), recursive=True)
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
          env={**os.environ, "AETHER_ROOT": _project_root()},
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
