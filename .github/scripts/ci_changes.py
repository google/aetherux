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

"""Decides which CI jobs a pull request needs from its changed file paths.

Used by the `changes` job in `.github/workflows/ci.yml`. Pushes to `main`,
merge groups, and manual dispatches pass `--all` so every job runs. On pull
requests, any unrecognized path or git error fails open (runs all jobs) so a
new directory can never silently bypass CI.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from typing import Iterable

JOBS = ("web", "dart_format", "flutter", "bazel", "apple", "android", "evals_smoke", "game")

_SHARED_BAZEL_FILES = frozenset({
    "MODULE.bazel",
    "WORKSPACE",
    "WORKSPACE.bazel",
    "WORKSPACE.bzlmod",
    ".bazelrc",
    ".bazelversion",
    ".bazelignore",
    "BUILD",
    "BUILD.bazel",
    "defs.bzl",
    "maven_install.json",
})

_SHARED_BAZEL_PREFIXES = ("bazel/", "build_defs/", "deps/")

_GRADLE_FILES = frozenset({
    "build.gradle.kts",
    "settings.gradle.kts",
    "gradle.properties",
    "gradlew",
    "gradlew.bat",
})

_BAZEL_ONLY_ROOT_FILES = frozenset({
    "README.md",
    "llms.txt",
    "Dockerfile",
    ".dockerignore",
    ".mcp.json",
    "Makefile",
    "install.sh",
    "glama.json",
    "server.json",
    "smithery.yaml",
})

_NON_BUILD_FILES = frozenset({
    "AGENTS.md",
    "CHANGELOG.md",
    "CODE_OF_CONDUCT.md",
    "CONTRIBUTING.md",
    "LICENSE",
    "SECURITY.md",
    ".gitignore",
})

_NON_BUILD_PREFIXES = (
    "packaging/",
    "skills/",
    "samples/",
)


def all_jobs(enabled: bool = True) -> dict[str, bool]:
  return {job: enabled for job in JOBS}


def _enable(result: dict[str, bool], *jobs: str) -> None:
  for job in jobs:
    result[job] = True


def _normalize(path: str) -> str:
  p = path.strip()
  while p.startswith("./"):
    p = p[2:]
  return p


def classify(paths: Iterable[str]) -> dict[str, bool]:
  """Maps changed repository-relative paths to `{job: should_run}`."""
  normalized = [_normalize(p) for p in paths if p and p.strip()]
  if not normalized:
    return all_jobs(True)

  result = all_jobs(False)

  for p in normalized:
    if p.endswith(".dart"):
      result["dart_format"] = True

    if p in (
        ".github/workflows/ci.yml",
        ".github/scripts/ci_changes.py",
    ):
      return all_jobs(True)

    if p in (
        ".github/scripts/trim_bazel_disk_cache.py",
        ".github/scripts/affected_targets.py",
    ):
      _enable(result, "bazel", "apple")
      continue
    if p == ".github/bazel_targets.txt":
      _enable(result, "bazel")
      continue
    if p in (
        ".github/apple_bazel_targets.txt",
        ".github/scripts/apple_shards.py",
    ):
      _enable(result, "apple")
      continue
    if p.startswith(".github/"):
      continue

    if p in _SHARED_BAZEL_FILES or p.startswith(_SHARED_BAZEL_PREFIXES):
      _enable(result, "bazel", "apple", "flutter", "web", "evals_smoke")
      continue

    if p in _GRADLE_FILES or p.startswith("gradle/"):
      _enable(result, "android", "bazel")
      continue

    if p.startswith("client/android/"):
      _enable(result, "android", "bazel")
      continue
    if p.startswith("client/ios/"):
      _enable(result, "apple", "bazel")
      continue
    if p.startswith("client/flutter/"):
      _enable(result, "flutter", "bazel")
      continue
    if p.startswith("client/web/host/"):
      _enable(result, "web")
      continue
    if p.startswith("client/web/"):
      _enable(result, "web", "bazel", "evals_smoke")
      continue
    if p.startswith("client/core/") or p.startswith("client/"):
      _enable(result, "bazel", "apple", "flutter", "web", "evals_smoke")
      continue

    if p.startswith("apps/aetherux/src/compose/"):
      _enable(result, "bazel")
      continue
    if p.startswith("apps/aetherux/src/flutter/"):
      _enable(result, "flutter", "bazel")
      continue
    if p.startswith("apps/aetherux/src/swiftui/"):
      _enable(result, "apple", "bazel")
      continue
    if p.startswith("apps/aetherux/src/docs/"):
      # Apple type-checks Swift doc snippets; web checks published size bounds.
      _enable(result, "bazel", "apple", "web")
      continue
    if p.startswith("apps/"):
      _enable(result, "bazel", "apple", "flutter", "web", "evals_smoke")
      continue

    if p.startswith("compilers/compose/"):
      _enable(result, "bazel", "evals_smoke")
      continue
    if p.startswith("compilers/flutter/"):
      _enable(result, "flutter", "bazel", "evals_smoke")
      continue
    if p.startswith("compilers/swiftui/"):
      _enable(result, "apple", "bazel", "evals_smoke")
      continue
    if p.startswith("compilers/"):
      _enable(result, "bazel", "apple", "flutter", "evals_smoke")
      continue

    if p.startswith("bindings/"):
      _enable(result, "apple", "bazel")
      continue

    if p.startswith("chart_live/packages/") and p.endswith(".md"):
      continue
    if p.startswith((
        "chart_live/packages/chart-live/",
        "chart_live/packages/mermaid-live/",
    )):
      continue
    if p.startswith("chart_live/mobile/"):
      _enable(result, "apple", "bazel")
      continue
    if p.startswith("chart_live/"):
      _enable(result, "bazel", "apple", "flutter", "evals_smoke")
      continue

    if p.startswith(("core/", "common/", "protocol/")):
      _enable(result, "bazel", "apple", "flutter", "web", "evals_smoke", "game")
      continue

    if p.startswith(("native_views/game/", "skills/aether_game/", "samples/gem_collector/")):
      _enable(result, "game", "bazel")
      continue

    if p.startswith(("native_views/", "conformance/", "fonts/", "server/")):
      _enable(result, "bazel", "apple", "flutter", "evals_smoke")
      continue

    if p == "tools/check_dart_format.py":
      _enable(result, "dart_format", "bazel")
      continue
    if p == "tools/testing/run_flutter_tests.py":
      _enable(result, "flutter", "bazel")
      continue
    if p.startswith("tools/testing/run_web_") or p == "tools/check_runtime_sizes.py":
      _enable(result, "web", "bazel")
      continue
    if p == "tools/testing/ci_scripts_test.py":
      _enable(result, "bazel")
      continue
    if p.startswith("tools/"):
      _enable(result, "bazel", "apple", "flutter", "evals_smoke")
      continue

    if p in _BAZEL_ONLY_ROOT_FILES or p.startswith(("bin/", "docs/")):
      _enable(result, "bazel")
      continue

    if p.startswith(("evals/src/", "evals/tests/", "evals/tools/", "evals/tasks/")) or p in (
        "evals/run_evals.ts",
        "evals/BUILD",
        "evals/package.json",
    ):
      _enable(result, "bazel", "evals_smoke")
      continue
    if p.startswith("evals/"):
      continue

    if p in _NON_BUILD_FILES or p.startswith(_NON_BUILD_PREFIXES):
      continue

    # Unrecognized top-level path: fail open so new code can't bypass CI.
    _enable(result, "bazel", "apple", "flutter", "web", "android", "evals_smoke")

  return result


def changed_files_since(base: str) -> list[str] | None:
  """Returns files changed between `base` and `HEAD`, or None on git error."""
  proc = subprocess.run(
      ["git", "diff", "--name-only", f"{base}...HEAD"],
      capture_output=True,
      text=True,
      check=False,
  )
  if proc.returncode != 0:
    print(
        f"ci_changes: git diff failed (rc={proc.returncode}): "
        f"{proc.stderr.strip()}; failing open",
        file=sys.stderr,
    )
    return None
  return [line for line in proc.stdout.splitlines() if line.strip()]


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__)
  group = parser.add_mutually_exclusive_group(required=True)
  group.add_argument("--all", action="store_true", help="Enable every job.")
  group.add_argument(
      "--base",
      help="Git base commit or ref to diff against HEAD.",
  )
  args = parser.parse_args(argv)

  if args.all:
    result = all_jobs(True)
    print("ci_changes: --all -> running every job", file=sys.stderr)
  else:
    files = changed_files_since(args.base)
    if files is None:
      result = all_jobs(True)
    else:
      result = classify(files)
      enabled = [k for k, v in result.items() if v]
      print(
          f"ci_changes: {len(files)} changed file(s) -> jobs: "
          f"{', '.join(enabled) or '(python-tools only)'}",
          file=sys.stderr,
      )

  lines = [f"{job}={'true' if result[job] else 'false'}\n" for job in JOBS]
  output_path = os.environ.get("GITHUB_OUTPUT")
  if output_path:
    with open(output_path, "a", encoding="utf-8") as f:
      f.writelines(lines)
  else:
    sys.stdout.writelines(lines)
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
