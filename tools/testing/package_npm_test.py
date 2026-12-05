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

"""Tests for tools/package_npm.py (the @aetherux/mcp npm packages)."""

import importlib.util
import io
import json
import os
import tarfile
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)


def _load():
  spec = importlib.util.spec_from_file_location(
      "package_npm", os.path.join(_TOOLS_DIR, "package_npm.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError("tools/package_npm.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


npm = _load()


def _fake_tarball(path: str, files: dict[str, bytes]) -> None:
  with tarfile.open(path, "w:gz") as tar:
    for name, data in files.items():
      info = tarfile.TarInfo(name)
      info.size = len(data)
      info.mode = 0o755 if name.endswith("aether_render") else 0o644
      tar.addfile(info, io.BytesIO(data))


class PackageNpmTest(unittest.TestCase):

  def test_builds_main_and_platform_packages(self):
    with tempfile.TemporaryDirectory() as tmp:
      files = {
          "aether/bin/aether_render": b"\x7fELF",
          "aether/lib/fonts/Roboto-Regular.ttf": b"font",
          "aether/lib/harnesses/web_playwright.mjs": b"// adapter",
          "aether/version.json": b'{"version": "2.0.0", "flavor": "mcp"}',
      }
      for target in ("linux-x64", "darwin-arm64"):
        _fake_tarball(
            os.path.join(tmp, npm.tarball_name("2.0.0", target)), files
        )
      out = os.path.join(tmp, "out")
      dirs = npm.build_npm_packages("2.0.0", tmp, out)
      self.assertEqual(
          [os.path.basename(d) for d in dirs],
          [
              "aetherux-mcp",
              "aetherux-mcp-darwin-arm64",
              "aetherux-mcp-linux-x64",
          ],
      )
      with open(os.path.join(out, "aetherux-mcp", "package.json")) as f:
        main = json.load(f)
      self.assertEqual(main["name"], "@aetherux/mcp")
      self.assertEqual(main["bin"], {"aether-mcp": "bin/aether-mcp.js"})
      self.assertEqual(main["mcpName"], "io.github.google/aetherux")
      self.assertEqual(
          main["optionalDependencies"],
          {
              "@aetherux/mcp-darwin-arm64": "2.0.0",
              "@aetherux/mcp-linux-x64": "2.0.0",
          },
      )
      with open(
          os.path.join(out, "aetherux-mcp-linux-x64", "package.json")
      ) as f:
        plat = json.load(f)
      self.assertEqual((plat["os"], plat["cpu"]), (["linux"], ["x64"]))
      binary = os.path.join(
          out, "aetherux-mcp-linux-x64", "bin", "aether_render"
      )
      self.assertTrue(os.access(binary, os.X_OK))
      main_dir = os.path.join(out, "aetherux-mcp")
      for rel in (
          "bin/aether-mcp.js",
          "lib/fonts/Roboto-Regular.ttf",
          "lib/harnesses/web_playwright.mjs",
          "version.json",
          "README.md",
          "LICENSE",
      ):
        self.assertTrue(os.path.isfile(os.path.join(main_dir, rel)), rel)

  def test_needs_at_least_one_tarball(self):
    with tempfile.TemporaryDirectory() as tmp:
      with self.assertRaises(FileNotFoundError):
        npm.build_npm_packages("2.0.0", tmp, os.path.join(tmp, "out"))

  def test_a_tarball_without_fonts_is_rejected(self):
    with tempfile.TemporaryDirectory() as tmp:
      _fake_tarball(
          os.path.join(tmp, npm.tarball_name("2.0.0", "linux-x64")),
          {"aether/bin/aether_render": b"x", "aether/version.json": b"{}"},
      )
      with self.assertRaisesRegex(FileNotFoundError, "lib/fonts"):
        npm.build_npm_packages("2.0.0", tmp, os.path.join(tmp, "out"))


if __name__ == "__main__":
  unittest.main()
