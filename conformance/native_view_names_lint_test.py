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

"""No compiler, runtime, server or tool names a native view package.

Everything a native view needs lives in `native_views/<pkg>/`; Aether learns
it from the package's manifest (`native_views/registry`). This test derives
every first-party package's names from its manifest (component, package name,
directory, and the directory in snake case) and fails when one appears in code
or string literals outside `native_views/`. Comments, tests, test data and
docs may mention packages.
"""

import json
import os
import re
import unittest

_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Directories and files the lint covers, relative to the project root.
_SCOPES = (
    "client",
    "common",
    "compilers",
    "core",
    "protocol",
    "server",
    "tools",
    "defs.bzl",
    "settings.gradle.kts",
)

_EXTENSIONS = frozenset({
    ".bzl",
    ".dart",
    ".js",
    ".kt",
    ".kts",
    ".mjs",
    ".proto",
    ".py",
    ".rs",
    ".sh",
    ".swift",
    ".ts",
})

_SKIP_DIRS = frozenset(
    {"node_modules", "dist", "build", "target", ".cache", "__pycache__"}
)

# Platform symbols that share a package's component name: never a reference
# to the package.
_PLATFORM_SYMBOLS = (
    re.compile(r"android\.media\.MediaPlayer"),
    re.compile(r"(?:apple_frameworks|deps/apple):MediaPlayer"),
    re.compile(r"^\s*import\s+MediaPlayer\s*$", re.MULTILINE),
)

# A file importing one of these platform classes uses the bare name for it.
_PLATFORM_IMPORTS = (
    (
        re.compile(r"^import android\.media\.MediaPlayer$", re.MULTILINE),
        "MediaPlayer",
    ),
)

# Files allowed to name packages, each with the reason. Every entry must still
# match: remove it when its file is fixed. Keep it empty.
_ALLOWED: dict[str, str] = {}


def _is_test_path(rel: str) -> bool:
  name = rel.rsplit("/", 1)[-1]
  return (
      name == "tests.rs"
      or name.endswith((
          "_test.rs",
          "_tests.rs",
          "_test.py",
          "_spec.ts",
          ".test.ts",
          "_test.ts",
          "Test.kt",
          "Test.swift",
          "_test.dart",
      ))
      or any(
          part in rel
          for part in (
              "/tests/",
              "/test/",
              "/testdata/",
              "/testing/",
              "/typecheck/",
              "/harness/",
          )
      )
  )


def _strip_comments(text: str, ext: str, name: str) -> str:
  """`text` without comments (and, for Rust, without its trailing test module)."""
  if ext == ".rs":
    m = re.search(
        r"^#\[cfg\(test\)\]\s*\n(\s*#\[[^\n]*\]\s*\n)*\s*mod ",
        text,
        re.MULTILINE,
    )
    if m:
      text = text[: m.start()]
  if ext in (".py", ".bzl") or name == "BUILD":
    text = re.sub(
        r'"""[\s\S]*?"""', lambda m: "\n" * m.group(0).count("\n"), text
    )
    text = re.sub(
        r"'''[\s\S]*?'''", lambda m: "\n" * m.group(0).count("\n"), text
    )
    return re.sub(r"(?m)#.*$", "", text)
  text = re.sub(
      r"/\*[\s\S]*?\*/", lambda m: "\n" * m.group(0).count("\n"), text
  )
  return re.sub(r"(?m)(^|[^:\"'\\])//.*$", r"\1", text)


def package_tokens(root: str = _ROOT) -> dict[str, str]:
  """Every first-party package's names, each mapped to its directory."""
  tokens = {}
  base = os.path.join(root, "native_views")
  for d in sorted(os.listdir(base)):
    path = os.path.join(base, d, "aether_native_view.json")
    if not os.path.isfile(path):
      continue
    with open(path, encoding="utf-8") as f:
      manifest = json.load(f)
    names = {manifest["component"], manifest["name"]}
    if "-" in d:
      names |= {d, d.replace("-", "_")}
    for n in names:
      tokens[n] = d
  return tokens


def find_offenders(root: str = _ROOT) -> dict[str, list[tuple[int, str]]]:
  """`{path: [(line, name), ...]}` for every package name outside native_views/."""
  tokens = package_tokens(root)
  alternatives = "|".join(
      re.escape(t) for t in sorted(tokens, key=len, reverse=True)
  )
  # A snake/kebab directory name may prefix a longer identifier
  # (`three_live_kernels_table`); a component or package name must stand alone.
  pattern = re.compile(
      r"(?<![A-Za-z0-9_])(" + alternatives + r")(?![A-Za-z0-9])"
  )
  offenders: dict[str, list[tuple[int, str]]] = {}
  for scope in _SCOPES:
    base = os.path.join(root, scope)
    paths = []
    if os.path.isfile(base):
      paths.append(base)
    for dirpath, dirnames, filenames in os.walk(base):
      dirnames[:] = [d for d in dirnames if d not in _SKIP_DIRS]
      paths.extend(os.path.join(dirpath, f) for f in filenames)
    for path in paths:
      rel = os.path.relpath(path, root).replace(os.sep, "/")
      name = os.path.basename(path)
      ext = os.path.splitext(name)[1]
      if (ext not in _EXTENSIONS and name != "BUILD") or ".min." in name:
        continue
      if _is_test_path(rel):
        continue
      try:
        with open(path, encoding="utf-8") as f:
          text = f.read()
      except (UnicodeDecodeError, OSError):
        continue
      body = _strip_comments(text, ext, name)
      platform_names = {
          bare for imp, bare in _PLATFORM_IMPORTS if imp.search(text)
      }
      for symbol in _PLATFORM_SYMBOLS:
        body = symbol.sub("", body)
      for lineno, line in enumerate(body.splitlines(), 1):
        for m in pattern.finditer(line):
          token = m.group(1)
          if token in platform_names:
            continue
          # `three_live` matched as a prefix must be the snake directory name.
          if m.end() < len(line) and line[m.end()] == "_" and "_" not in token:
            continue
          offenders.setdefault(rel, []).append((lineno, token))
  return offenders


class NativeViewNamesLintTest(unittest.TestCase):

  def test_tokens_cover_every_package(self):
    tokens = package_tokens()
    self.assertGreaterEqual(len(set(tokens.values())), 1, tokens)

  def test_no_package_named_outside_native_views(self):
    offenders = find_offenders()
    unexpected = {
        rel: hits for rel, hits in offenders.items() if rel not in _ALLOWED
    }
    lines = []
    for rel, hits in sorted(unexpected.items()):
      lines.extend(f"  {rel}:{lineno}: {token}" for lineno, token in hits)
    self.assertFalse(
        lines,
        "Native view packages named outside native_views/ (derive what you"
        " need from the manifest through native_views/registry instead):\n"
        + "\n".join(lines),
    )

  def test_allowlist_has_no_stale_entries(self):
    offenders = find_offenders()
    stale = sorted(rel for rel in _ALLOWED if rel not in offenders)
    self.assertFalse(stale, f"Remove fixed files from _ALLOWED: {stale}")


if __name__ == "__main__":
  unittest.main()
