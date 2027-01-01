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
affected_targets = _load("affected_targets")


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
    self.assertTrue(res["evals_smoke"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["android"])
    self.assertFalse(res["dart_format"])

  def test_web_host_runs_web_only(self):
    res = ci_changes.classify(["client/web/host/src/element.ts"])
    self.assertTrue(res["web"])
    self.assertFalse(res["bazel"])
    self.assertFalse(res["evals_smoke"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["android"])

  def test_app_docs_runs_bazel_apple_web_without_evals_smoke(self):
    res = ci_changes.classify(["apps/aetherux/src/docs/navigation.md"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["web"])
    self.assertFalse(res["evals_smoke"])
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
    res = ci_changes.classify([
        "CHANGELOG.md",
        "AGENTS.md",
        "CONTRIBUTING.md",
        ".github/dependabot.yml",
    ])
    self.assertEqual(res, ci_changes.all_jobs(False))

  def test_readme_runs_bazel_without_evals_smoke(self):
    res = ci_changes.classify(["README.md"])
    self.assertTrue(res["bazel"])
    self.assertFalse(res["evals_smoke"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["web"])
    self.assertFalse(res["android"])

  def test_chart_live_standalone_packages_and_docs_skip_heavy_jobs(self):
    for path in (
        "chart_live/packages/chart-live/README.md",
        "chart_live/packages/chart-live/bin/chart-live.js",
        "chart_live/packages/mermaid-live/src/index.ts",
        "chart_live/packages/d3-live/README.md",
    ):
      with self.subTest(path=path):
        self.assertEqual(ci_changes.classify([path]), ci_changes.all_jobs(False))

  def test_chart_live_d3_source_runs_bazel_apple_flutter_and_evals_smoke(self):
    res = ci_changes.classify(["chart_live/packages/d3-live/src/index.ts"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["flutter"])
    self.assertTrue(res["evals_smoke"])

  def test_evals_code_runs_bazel_and_evals_smoke(self):
    res = ci_changes.classify(["evals/src/prompts.ts"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["evals_smoke"])
    self.assertFalse(res["apple"])
    self.assertFalse(res["flutter"])
    self.assertFalse(res["web"])
    self.assertFalse(res["android"])

  def test_evals_docs_skip_heavy_jobs(self):
    res = ci_changes.classify(["evals/README.md"])
    self.assertEqual(res, ci_changes.all_jobs(False))

  def test_unknown_top_level_path_fails_open(self):
    res = ci_changes.classify(["brand_new_runtime/main.rs"])
    self.assertTrue(res["bazel"])
    self.assertTrue(res["apple"])
    self.assertTrue(res["flutter"])
    self.assertTrue(res["web"])
    self.assertTrue(res["android"])
    self.assertTrue(res["evals_smoke"])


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


class AffectedTargetsTest(unittest.TestCase):

  def _make_repo(self, root):
    for rel in ("BUILD", "pkg/BUILD", "pkg/sub/file.rs", "other/untracked.txt"):
      path = os.path.join(root, rel)
      os.makedirs(os.path.dirname(path), exist_ok=True)
      with open(path, "w", encoding="utf-8") as f:
        f.write("")
    targets = os.path.join(root, "targets.txt")
    with open(targets, "w", encoding="utf-8") as f:
      f.write("# comment\n//...\n-//pkg:excluded_test\n")
    return targets

  def test_parse_git_name_status_handles_renames(self):
    out = "M\ta.rs\nD\tb.rs\nR100\told.rs\tnew.rs\n"
    self.assertEqual(
        affected_targets.parse_git_name_status(out),
        [("M", "a.rs"), ("D", "b.rs"), ("D", "old.rs"), ("M", "new.rs")],
    )

  def test_enclosing_package_walks_up_to_nearest_build(self):
    with tempfile.TemporaryDirectory() as root:
      self._make_repo(root)
      self.assertEqual(
          affected_targets.find_enclosing_package(root, "pkg/sub/file.rs"),
          ("pkg", "sub/file.rs"),
      )
      self.assertEqual(
          affected_targets.find_enclosing_package(root, "other/untracked.txt"),
          ("", "other/untracked.txt"),
      )

  def test_global_change_fails_open(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      res, fell_open = affected_targets.compute_affected_targets(
          root, targets, [("M", "MODULE.bazel")], query_fn=lambda *_: []
      )
      self.assertTrue(fell_open)
      self.assertEqual(res, ["//...", "-//pkg:excluded_test"])

  def test_bzl_change_fails_open(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      res, fell_open = affected_targets.compute_affected_targets(
          root, targets, [("M", "pkg/rules.bzl")], query_fn=lambda *_: []
      )
      self.assertTrue(fell_open)
      self.assertEqual(res, ["//...", "-//pkg:excluded_test"])

  def test_deleted_build_fails_open(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      res, fell_open = affected_targets.compute_affected_targets(
          root, targets, [("D", "pkg/BUILD")], query_fn=lambda *_: []
      )
      self.assertTrue(fell_open)

  def test_narrowed_source_file_queries_known_labels_then_rdeps(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      seen_queries = []

      def fake_query(_bazel, expr, _root):
        seen_queries.append(expr)
        if len(seen_queries) == 1:
          return ["//pkg:sub/file.rs", "//pkg:unit_test"]
        return ["//pkg:unit_test"]

      res, fell_open = affected_targets.compute_affected_targets(
          root,
          targets,
          [("M", "pkg/sub/file.rs"), ("M", "other/untracked.txt")],
          query_fn=fake_query,
      )
      self.assertFalse(fell_open)
      self.assertEqual(res, ["//pkg:unit_test"])
      self.assertIn("//pkg:sub/file.rs", seen_queries[1])
      self.assertNotIn("untracked.txt", seen_queries[1])
      self.assertIn("manual", seen_queries[1])
      self.assertIn("//pkg:excluded_test", seen_queries[1])

  def test_unreferenced_file_returns_empty_without_failing_open(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      res, fell_open = affected_targets.compute_affected_targets(
          root,
          targets,
          [("M", "other/untracked.txt")],
          query_fn=lambda *_: ["//:something_else"],
      )
      self.assertFalse(fell_open)
      self.assertEqual(res, [])

  def test_query_failure_fails_open(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      res, fell_open = affected_targets.compute_affected_targets(
          root, targets, [("M", "pkg/sub/file.rs")], query_fn=lambda *_: None
      )
      self.assertTrue(fell_open)
      self.assertEqual(res, ["//...", "-//pkg:excluded_test"])

  def test_build_file_edit_uses_package_all(self):
    with tempfile.TemporaryDirectory() as root:
      targets = self._make_repo(root)
      seen = []

      def fake_query(_bazel, expr, _root):
        seen.append(expr)
        return ["//pkg:unit_test"]

      res, fell_open = affected_targets.compute_affected_targets(
          root, targets, [("M", "pkg/BUILD")], query_fn=fake_query
      )
      self.assertFalse(fell_open)
      self.assertEqual(res, ["//pkg:unit_test"])
      self.assertEqual(len(seen), 1)
      self.assertIn("//pkg:all", seen[0])


if __name__ == "__main__":
  unittest.main()
