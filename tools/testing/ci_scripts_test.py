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

"""Unit tests for `.github/scripts/ci_changes.py` and `trim_bazel_disk_cache.py`."""

import importlib.util
import os
import tempfile
import unittest

_REPO_ROOT = os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
_SCRIPTS_DIR = os.path.join(_REPO_ROOT, ".github", "scripts")


def _load(name):
  path = os.path.join(_SCRIPTS_DIR, f"{name}.py")
  spec = importlib.util.spec_from_file_location(name, path)
  if spec is None or spec.loader is None:
    raise ImportError(f"{path} not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


ci_changes = _load("ci_changes")
trim_cache = _load("trim_bazel_disk_cache")


class CiChangesTest(unittest.TestCase):

  def test_empty_list_fails_open(self):
    self.assertEqual(ci_changes.classify([]), ci_changes.all_jobs(True))

  def test_ci_workflow_runs_everything(self):
    self.assertEqual(
        ci_changes.classify([".github/workflows/ci.yml"]),
        ci_changes.all_jobs(True),
    )

  def test_android_only_skips_apple_flutter_web_dart(self):
    res = ci_changes.classify(
        ["client/android/compose/test/AppFunctionsRobolectricTest.kt"]
    )
    self.assertTrue(res["android"])
    self.assertTrue(res["bazel"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["web"])
    self.assertFalse(res["dart_format"])

  def test_ios_only_skips_android_flutter_web_dart(self):
    res = ci_changes.classify(["client/ios/swiftui/sdk/CachedImage.swift"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["bazel"])
    self.assertFalse(res["android"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["web"])
    self.assertFalse(res["dart_format"])

  def test_flutter_dart_runs_flutter_bazel_and_dart_format(self):
    res = ci_changes.classify(["client/flutter/sdk/lib/src/foo.dart"])
    self.assertTrue(res["flutter"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["dart_format"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["android"])
    self.assertFalse(res["web"])

  def test_web_runtime_skips_apple_flutter_android(self):
    res = ci_changes.classify(["client/web/runtime/src/plugins/spa.ts"])
    self.assertTrue(res["web"])
    self.assertTrue(res["bazel"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["android"])
    self.assertFalse(res["dart_format"])

  def test_app_docs_runs_bazel_apple_web(self):
    res = ci_changes.classify(["apps/aetherux/src/docs/navigation.md"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["web"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["android"])

  def test_core_runs_all_cross_platform_jobs(self):
    res = ci_changes.classify(["core/src/layout.rs"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["flutter"])
    self.assertTrue(res["web"])
    self.assertFalse(res["android"])
    self.assertFalse(res["dart_format"])

  def test_non_build_files_skip_heavy_jobs(self):
    res = ci_changes.classify(["CHANGELOG.md", ".github/dependabot.yml"])
    self.assertEqual(res, ci_changes.all_jobs(False))

  def test_unknown_top_level_path_fails_open(self):
    res = ci_changes.classify(["brand_new_runtime/main.rs"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["flutter"])
    self.assertTrue(res["web"])
    self.assertTrue(res["android"])


class TrimBazelDiskCacheTest(unittest.TestCase):

  def _write(self, root, rel, size, mtime):
    path = os.path.join(root, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
      f.write(b"x" * size)
    os.utime(path, (mtime, mtime))
    return path

  def test_keeps_ac_and_small_base_libs_drops_giant_binaries_first(self):
    with tempfile.TemporaryDirectory() as root:
      now = 1_700_000_000.0
      # Older foundational libs built early in the same run (small).
      ac = self._write(root, "ac/aa/entry1", 1024, now - 3000)
      proto = self._write(root, "cas/01/proto_obj", 2000, now - 3000)
      rlib = self._write(root, "cas/02/boa_rlib", 4000, now - 2000)
      # Newer giant linked binary built at the end of the run.
      big_bin = self._write(root, "cas/ff/test_binary", 10000, now)

      # Budget fits ac + proto + rlib (7024 B), not big_bin (17024 B total).
      limit_gib = 8000 / (2**30)
      stats = trim_cache.trim_disk_cache(root, limit_gib)

      self.assertEqual(stats["removed_stale"], 0)
      self.assertEqual(stats["removed_largest"], 1)
      self.assertTrue(os.path.exists(ac))
      self.assertTrue(os.path.exists(proto))
      self.assertTrue(os.path.exists(rlib))
      self.assertFalse(os.path.exists(big_bin))

  def test_evicts_stale_entries_from_earlier_runs_before_fresh_blobs(self):
    with tempfile.TemporaryDirectory() as root:
      now = 1_700_000_000.0
      # Stale small blob from yesterday.
      stale = self._write(root, "cas/aa/old_commit", 3000, now - 86400)
      # Fresh big blob from this run.
      fresh = self._write(root, "cas/bb/this_run", 6000, now)

      limit_gib = 6500 / (2**30)
      stats = trim_cache.trim_disk_cache(root, limit_gib)

      self.assertEqual(stats["removed_stale"], 1)
      self.assertEqual(stats["removed_largest"], 0)
      self.assertFalse(os.path.exists(stale))
      self.assertTrue(os.path.exists(fresh))


if __name__ == "__main__":
  unittest.main()
