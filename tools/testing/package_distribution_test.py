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

"""Tests for tools/package_distribution.py: fonts, packs, flavors, checksums."""

import gzip
import importlib.util
import os
import tarfile
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)


def _load_packager():
  spec = importlib.util.spec_from_file_location(
      "package_distribution",
      os.path.join(_TOOLS_DIR, "package_distribution.py"),
  )
  if spec is None or spec.loader is None:
    raise ImportError("tools/package_distribution.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


pkg = _load_packager()


def _write(path: str, data: bytes = b"x") -> None:
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "wb") as f:
    f.write(data)


class FontTablesTest(unittest.TestCase):

  def test_reads_the_renderers_font_tables(self):
    primary, packs = pkg.read_font_tables()
    self.assertIn("Roboto-Regular.ttf", primary)
    self.assertEqual(sorted(packs), ["cjk", "emoji", "rtl"])
    for faces in packs.values():
      self.assertTrue(all("/" not in f and f.endswith(".ttf") for f in faces))
    self.assertEqual(len(packs["cjk"]), 4)
    # The default install has what tools need without a download.
    for pack in pkg.DEFAULT_FONT_PACKS:
      self.assertIn(pack, packs)
    self.assertNotIn("cjk", pkg.DEFAULT_FONT_PACKS)

  def test_rejects_a_source_without_the_tables(self):
    with tempfile.TemporaryDirectory() as tmp:
      bogus = os.path.join(tmp, "fast_text.rs")
      _write(bogus, b"pub const NOTHING: u8 = 0;\n")
      with self.assertRaises(ValueError):
        pkg.read_font_tables(bogus)


class StageFontsTest(unittest.TestCase):

  def test_copies_faces_and_their_licenses(self):
    with tempfile.TemporaryDirectory() as tmp:
      root = os.path.join(tmp, "fonts")
      _write(os.path.join(root, "Roboto-Regular.ttf"), b"font")
      _write(os.path.join(root, "NotoSerif.ttf"))
      _write(os.path.join(root, "README.md"), b"index")
      _write(os.path.join(root, "LICENSE-Apache.txt"), b"apache")
      _write(os.path.join(root, "LICENSE-OFL.txt"), b"ofl")
      dest = os.path.join(tmp, "dest")
      copied = pkg.stage_fonts(
          root, ["Roboto-Regular.ttf", "NotoSerif.ttf"], dest
      )
      for name in ("README.md", "LICENSE-Apache.txt", "LICENSE-OFL.txt"):
        self.assertTrue(os.path.isfile(os.path.join(dest, name)), name)
      self.assertEqual(
          copied,
          len(b"font") + 1 + len(b"index") + len(b"apache") + len(b"ofl"),
      )

  def test_licenses_may_come_from_another_root(self):
    with tempfile.TemporaryDirectory() as tmp:
      runfiles = os.path.join(tmp, "runfiles")
      source = os.path.join(tmp, "source")
      _write(os.path.join(runfiles, "R.ttf"), b"font")
      _write(os.path.join(source, "LICENSE-Apache.txt"), b"apache")
      dest = os.path.join(tmp, "dest")
      with self.assertRaisesRegex(FileNotFoundError, "no license"):
        pkg.stage_fonts(runfiles, ["R.ttf"], dest)
      pkg.stage_fonts(runfiles, ["R.ttf"], dest, [source])
      self.assertTrue(os.path.isfile(os.path.join(dest, "LICENSE-Apache.txt")))

  def test_names_a_missing_face(self):
    with tempfile.TemporaryDirectory() as tmp:
      with self.assertRaisesRegex(FileNotFoundError, "Missing.ttf"):
        pkg.stage_fonts(tmp, ["Missing.ttf"], os.path.join(tmp, "dest"))

  def test_finds_fonts_in_the_renderers_runfiles(self):
    primary, _ = pkg.read_font_tables()
    with tempfile.TemporaryDirectory() as tmp:
      binary = os.path.join(tmp, "out", "aether_render")
      _write(binary)
      _write(os.path.join(binary + ".runfiles", "_main", "fonts", primary[0]))
      self.assertEqual(
          pkg.find_font_root(binary),
          os.path.join(binary + ".runfiles", "_main", "fonts"),
      )
      explicit = os.path.join(tmp, "explicit")
      _write(os.path.join(explicit, primary[0]))
      self.assertEqual(pkg.find_font_root(binary, explicit), explicit)


class DeterministicTarballTest(unittest.TestCase):

  def test_same_files_give_the_same_bytes(self):
    with tempfile.TemporaryDirectory() as tmp:
      src = os.path.join(tmp, "src")
      _write(os.path.join(src, "b/two.ttf"), b"2")
      _write(os.path.join(src, "a/one.ttf"), b"1")
      first = os.path.join(tmp, "first.tar.gz")
      second = os.path.join(tmp, "second.tar.gz")
      pkg.write_deterministic_tarball(src, first)
      os.utime(os.path.join(src, "a/one.ttf"), (12345, 12345))
      pkg.write_deterministic_tarball(src, second)
      with open(first, "rb") as f1, open(second, "rb") as f2:
        self.assertEqual(f1.read(), f2.read())
      with tarfile.open(first) as tar:
        self.assertEqual(tar.getnames(), ["a/one.ttf", "b/two.ttf"])
        self.assertTrue(all(m.mtime == 0 for m in tar.getmembers()))
      with gzip.open(first) as gz:
        gz.read()

  def test_font_packs_record_checksums_and_urls(self):
    with tempfile.TemporaryDirectory() as tmp:
      root = os.path.join(tmp, "src")
      _write(os.path.join(root, "a.ttf"), b"a")
      _write(os.path.join(root, "LICENSE-OFL.txt"), b"l")
      out = os.path.join(tmp, "out")
      os.makedirs(out)
      info = pkg.build_font_packs(
          root,
          {"demo": ["a.ttf"]},
          "9.9.9",
          out,
          "https://example.com/r",
      )
      entry = info["demo"]
      self.assertEqual(entry["file"], "aether-fonts-demo-v9.9.9.tar.gz")
      self.assertEqual(
          entry["url"], "https://example.com/r/aether-fonts-demo-v9.9.9.tar.gz"
      )
      self.assertEqual(
          entry["sha256"], pkg.sha256_file(os.path.join(out, entry["file"]))
      )
      self.assertFalse(
          os.path.exists(os.path.join(out, "staging", "fonts-demo"))
      )


class FlavorTest(unittest.TestCase):

  def test_tarball_names(self):
    self.assertEqual(
        pkg.tarball_name_for("full", "1.2.3", "linux-x64"),
        "aether-v1.2.3-linux-x64.tar.gz",
    )
    self.assertEqual(
        pkg.tarball_name_for("mcp", "1.2.3", "darwin-arm64"),
        "aether-mcp-v1.2.3-darwin-arm64.tar.gz",
    )

  def test_mcp_flavor_ships_one_binary_and_the_adapters(self):
    self.assertEqual(pkg.FLAVOR_BINARIES["mcp"], ("aether_render",))
    # fit, fix and inspect run inside aether_render, in both flavors.
    for gone in ("aether_fit_cli", "aether_fix_cli", "aether_inspect"):
      self.assertNotIn(gone, pkg.FLAVOR_BINARIES["full"])
    with tempfile.TemporaryDirectory() as tmp:
      staged = pkg.stage_harnesses(tmp)
      for name in (
          "web_playwright.mjs",
          "swiftui_render.sh",
          "compose_paparazzi.sh",
          "flutter_golden.sh",
          "README.md",
      ):
        self.assertIn(name, staged)
      self.assertTrue(
          os.access(os.path.join(tmp, "swiftui_render.sh"), os.X_OK)
      )
    self.assertTrue(os.path.isfile(pkg.MCP_DRIVER))

  def test_detects_binaries_that_need_an_internal_loader(self):
    with tempfile.TemporaryDirectory() as tmp:
      internal = os.path.join(tmp, "internal")
      _write(internal, b"\x7fELF" + b"\0" * 60 + b"/usr/grte/v5/lib64/ld.so\0")
      portable = os.path.join(tmp, "portable")
      _write(
          portable, b"\x7fELF" + b"\0" * 60 + b"/lib64/ld-linux-x86-64.so.2\0"
      )
      script = os.path.join(tmp, "script")
      _write(script, b"#!/bin/sh\n# /usr/grte/\n")
      self.assertTrue(pkg.uses_internal_loader(internal))
      self.assertFalse(pkg.uses_internal_loader(portable))
      self.assertFalse(pkg.uses_internal_loader(script))

  def test_rejects_an_unknown_flavor(self):
    with tempfile.TemporaryDirectory() as tmp:
      self.assertIsNone(
          pkg.package_distribution("1.0.0", "linux-x64", tmp, flavor="lite")
      )


class ChecksumsTest(unittest.TestCase):

  def test_replaces_lines_for_the_same_file(self):
    with tempfile.TemporaryDirectory() as tmp:
      sums = os.path.join(tmp, "SHA256SUMS")
      pkg.append_checksums(
          sums, [("aa", "linux.tar.gz"), ("ff", "fonts.tar.gz")]
      )
      pkg.append_checksums(
          sums, [("bb", "darwin.tar.gz"), ("ff", "fonts.tar.gz")]
      )
      pkg.append_checksums(sums, [("cc", "linux.tar.gz")])
      with open(sums) as f:
        self.assertEqual(
            f.read(),
            "bb  darwin.tar.gz\nff  fonts.tar.gz\ncc  linux.tar.gz\n",
        )


if __name__ == "__main__":
  unittest.main()
