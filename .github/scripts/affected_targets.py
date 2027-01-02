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

"""Computes the Bazel test targets affected by a pull request diff.

Uses `bazel query` reverse dependencies (`rdeps`) against the target universe in
`--targets-file` so pull requests only build and test targets reachable from the
changed files, while pushes to `main` still run every target.

Safety / fail-open rules:
  - Changes to global build or workflow files (`MODULE.bazel`, `*.bzl`,
    `.bazelrc`, `defs.bzl`, `bazel/`, `build_defs/`, `deps/`, the targets file,
    or CI scripts) fail open and return the full target list.
  - Changes to a `BUILD` / `BUILD.bazel` file mark all targets in that package
    (`//pkg:all`) as changed.
  - Deleted `BUILD` files fail open; other deleted files mark their nearest
    surviving enclosing package (`//pkg:all`) as changed.
  - Any `git` or `bazel query` failure fails open and returns the full target
    list.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from typing import Sequence

_GLOBAL_EXACT = frozenset({
    "MODULE.bazel",
    "WORKSPACE",
    "WORKSPACE.bazel",
    "WORKSPACE.bzlmod",
    ".bazelrc",
    ".bazelversion",
    ".bazelignore",
    "defs.bzl",
    "maven_install.json",
    ".github/workflows/ci.yml",
    ".github/bazel_targets.txt",
    ".github/apple_bazel_targets.txt",
    ".github/scripts/affected_targets.py",
    ".github/scripts/apple_shards.py",
})

_GLOBAL_PREFIXES = ("bazel/", "build_defs/", "deps/")


def parse_targets_file(path: str) -> tuple[list[str], list[str], list[str]]:
  """Returns `(raw_patterns, positive_patterns, negative_patterns)`."""
  raw: list[str] = []
  positive: list[str] = []
  negative: list[str] = []
  with open(path, encoding="utf-8") as f:
    for line in f:
      stripped = line.strip()
      if not stripped or stripped.startswith("#"):
        continue
      raw.append(stripped)
      if stripped.startswith("-"):
        negative.append(stripped[1:])
      else:
        positive.append(stripped)
  return raw, positive, negative


def is_global_change(path: str) -> bool:
  p = path.strip()
  while p.startswith("./"):
    p = p[2:]
  return (
      p in _GLOBAL_EXACT
      or p.startswith(_GLOBAL_PREFIXES)
      or p.endswith(".bzl")
  )


def find_enclosing_package(repo_root: str, rel_path: str) -> tuple[str, str] | None:
  """Returns `(pkg, file_rel_to_pkg)` for the nearest ancestor BUILD file."""
  rel_path = rel_path.strip().replace("\\", "/")
  while rel_path.startswith("./"):
    rel_path = rel_path[2:]
  cur = os.path.dirname(rel_path)
  while True:
    abs_dir = os.path.join(repo_root, cur) if cur else repo_root
    if os.path.isfile(os.path.join(abs_dir, "BUILD")) or os.path.isfile(
        os.path.join(abs_dir, "BUILD.bazel")
    ):
      file_rel = os.path.relpath(rel_path, cur) if cur else rel_path
      return cur, file_rel.replace("\\", "/")
    if not cur:
      return None
    cur = os.path.dirname(cur)


def pkg_label(pkg: str, target: str) -> str:
  return f"//{pkg}:{target}" if pkg else f"//:{target}"


def build_universe_expr(
    positive: Sequence[str], negative: Sequence[str]
) -> str:
  """Builds a Bazel query expression for the runnable test targets."""
  has_wildcard = any("..." in p for p in positive)
  if has_wildcard:
    pos_expr = " + ".join(positive)
    base = (
        f'kind(".*_test", {pos_expr}) '
        f'except attr(tags, "\\\\bmanual\\\\b", {pos_expr})'
    )
  else:
    base = f"set({' '.join(positive)})"
  if negative:
    neg_expr = " + ".join(negative)
    return f"({base}) except ({neg_expr})"
  return base


def parse_git_name_status(output: str) -> list[tuple[str, str]]:
  """Parses `git diff --name-status` output into `(status, path)` pairs.

  Renames and copies emit both the old path (as deleted) and the new path (as
  modified) so callers trace dependencies on both sides of the move.
  """
  changes: list[tuple[str, str]] = []
  for line in output.splitlines():
    if not line.strip():
      continue
    parts = line.split("\t")
    code = parts[0]
    if code.startswith(("R", "C")) and len(parts) >= 3:
      if code.startswith("R"):
        changes.append(("D", parts[1]))
      changes.append(("M", parts[2]))
    elif len(parts) >= 2:
      changes.append((code[0], parts[1]))
  return changes


def git_changed_files(base: str, repo_root: str) -> list[tuple[str, str]] | None:
  proc = subprocess.run(
      ["git", "diff", "--name-status", f"{base}...HEAD"],
      cwd=repo_root,
      capture_output=True,
      text=True,
      check=False,
  )
  if proc.returncode != 0:
    print(
        f"affected_targets: git diff failed (rc={proc.returncode}): "
        f"{proc.stderr.strip()}; failing open",
        file=sys.stderr,
    )
    return None
  return parse_git_name_status(proc.stdout)


def run_bazel_query(
    bazel: str, expr: str, repo_root: str
) -> list[str] | None:
  with tempfile.NamedTemporaryFile(
      mode="w", suffix=".bzlquery", encoding="utf-8", delete=False
  ) as tf:
    tf.write(expr)
    query_file = tf.name
  try:
    proc = subprocess.run(
        [bazel, "query", f"--query_file={query_file}"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        check=False,
    )
  finally:
    try:
      os.remove(query_file)
    except OSError:
      pass
  if proc.returncode != 0:
    tail = "\n".join(proc.stderr.strip().splitlines()[-10:])
    print(
        f"affected_targets: bazel query failed (rc={proc.returncode}):\n"
        f"{tail}\nfailing open",
        file=sys.stderr,
    )
    return None
  return [line.strip() for line in proc.stdout.splitlines() if line.strip()]


def compute_affected_targets(
    repo_root: str,
    targets_file: str,
    changes: Sequence[tuple[str, str]] | None,
    bazel: str = "bazel",
    query_fn=run_bazel_query,
) -> tuple[list[str], bool]:
  """Computes `(targets, fell_open)` for `changes` against `targets_file`."""
  raw, positive, negative = parse_targets_file(targets_file)
  if not changes:
    return raw, True

  pkg_wildcards: set[str] = set()
  candidate_files_by_pkg: dict[str, set[str]] = {}

  for status, rel_path in changes:
    if is_global_change(rel_path):
      print(
          f"affected_targets: global file changed ({rel_path}); failing open",
          file=sys.stderr,
      )
      return raw, True

    base_name = os.path.basename(rel_path)
    if base_name in ("BUILD", "BUILD.bazel"):
      if status == "D":
        print(
            f"affected_targets: deleted BUILD file ({rel_path}); failing open",
            file=sys.stderr,
        )
        return raw, True
      pkg = os.path.dirname(rel_path).replace("\\", "/")
      pkg_wildcards.add(pkg_label(pkg, "all"))
      continue

    enclosing = find_enclosing_package(repo_root, rel_path)
    if enclosing is None:
      print(
          f"affected_targets: no enclosing package for {rel_path}; failing open",
          file=sys.stderr,
      )
      return raw, True
    pkg, file_rel = enclosing

    if status == "D":
      pkg_wildcards.add(pkg_label(pkg, "all"))
    else:
      candidate_files_by_pkg.setdefault(pkg, set()).add(
          pkg_label(pkg, file_rel)
      )

  changed_exprs: list[str] = sorted(pkg_wildcards)

  # Check which changed files are actually known Bazel source targets by
  # querying `//pkg:*` for just the touched packages (no error on files like
  # build.gradle.kts or CHANGELOG.md that Bazel doesn't reference).
  if candidate_files_by_pkg:
    pkg_query = " + ".join(
        pkg_label(pkg, "*") for pkg in sorted(candidate_files_by_pkg)
    )
    known = query_fn(bazel, pkg_query, repo_root)
    if known is None:
      return raw, True
    known_set = set(known)
    for pkg in sorted(candidate_files_by_pkg):
      for label in sorted(candidate_files_by_pkg[pkg]):
        if label in known_set:
          changed_exprs.append(label)

  if not changed_exprs:
    return [], False

  universe = build_universe_expr(positive, negative)
  changed = " + ".join(changed_exprs)
  rdeps_query = f"({universe}) intersect rdeps(({universe}), ({changed}))"
  affected = query_fn(bazel, rdeps_query, repo_root)
  if affected is None:
    return raw, True
  return sorted(set(affected)), False


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument("--base", required=True, help="Git base SHA or ref.")
  parser.add_argument(
      "--targets-file", required=True, help="Path to the targets list file."
  )
  parser.add_argument(
      "--output",
      help="Write one target pattern per line to this file (else stdout).",
  )
  parser.add_argument("--bazel", default="bazel", help="Bazel executable.")
  parser.add_argument(
      "--repo-root", default=".", help="Path to the repository root."
  )
  args = parser.parse_args(argv)

  repo_root = os.path.abspath(args.repo_root)
  changes = git_changed_files(args.base, repo_root)
  targets, fell_open = compute_affected_targets(
      repo_root=repo_root,
      targets_file=args.targets_file,
      changes=changes,
      bazel=args.bazel,
  )

  if fell_open:
    print(
        f"affected_targets: running full target list ({len(targets)} pattern(s))",
        file=sys.stderr,
    )
  else:
    print(
        f"affected_targets: {len(targets)} affected test target(s)",
        file=sys.stderr,
    )

  body = "".join(f"{t}\n" for t in targets)
  if args.output:
    with open(args.output, "w", encoding="utf-8") as f:
      f.write(body)
  else:
    sys.stdout.write(body)
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
