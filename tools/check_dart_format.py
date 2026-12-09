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

"""Checks (or, with `--fix`, applies) `dart format` on every tracked Dart file.

    python3 tools/check_dart_format.py          # fails if any file would change
    python3 tools/check_dart_format.py --fix    # formats the files in place

Every file is formatted at the Dart SDK's current language version
(`--language-version=latest`), the style all of the repository's Dart sources
use. Plain `dart format` inside a package with a resolved package config
formats at the package's minimum SDK version instead, which is an older style
and produces different line breaks. CI pins the Dart SDK version (see the
`dart-format` job in `.github/workflows/ci.yml`); set `DART` to use a specific
`dart` binary.
"""

import argparse
import os
import shutil
import subprocess
import sys
from typing import Iterable, List, Optional

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

FIX_HINT = (
    "Dart files aren't dart format-clean. Run:\n\n"
    "  python3 tools/check_dart_format.py --fix\n\n"
    "Plain `dart format` inside a package formats at the package's minimum\n"
    "language version, an older style that gives different line breaks."
)


def select_dart_files(listed: Iterable[str], root: str) -> List[str]:
  """The `.dart` paths in `listed` (repo-relative) that exist under `root`.

  Tracked files deleted from the working tree are skipped: `dart format`
  fails on a missing path.
  """
  return sorted(
      p
      for p in listed
      if p.endswith(".dart") and os.path.isfile(os.path.join(root, p))
  )


def tracked_dart_files(root: str) -> List[str]:
  out = subprocess.run(
      ["git", "ls-files", "-z", "--", "*.dart"],
      cwd=root,
      check=True,
      capture_output=True,
  ).stdout.decode("utf-8")
  return select_dart_files((p for p in out.split("\0") if p), root)


def dart_format_command(dart: str, fix: bool) -> List[str]:
  cmd = [dart, "format", "--language-version=latest"]
  if not fix:
    cmd += ["--output=none", "--set-exit-if-changed"]
  return cmd


def find_dart() -> Optional[str]:
  return os.environ.get("DART") or shutil.which("dart")


def main(argv: Optional[List[str]] = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  parser.add_argument(
      "--fix", action="store_true", help="format the files in place"
  )
  args = parser.parse_args(argv)

  dart = find_dart()
  if not dart:
    print(
        "error: `dart` not found; install the Dart SDK"
        " (https://dart.dev/get-dart) or set DART.",
        file=sys.stderr,
    )
    return 2
  files = tracked_dart_files(REPO_ROOT)
  if not files:
    print("No tracked Dart files.")
    return 0
  result = subprocess.run(
      dart_format_command(dart, args.fix) + files, cwd=REPO_ROOT, check=False
  )
  if result.returncode != 0 and not args.fix:
    print(f"\n{FIX_HINT}", file=sys.stderr)
  return result.returncode


if __name__ == "__main__":
  sys.exit(main())
