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

"""Prints the CHANGELOG.md section for one version, for GitHub Release notes.

  python3 .github/scripts/release_notes.py CHANGELOG.md 1.0.0

The section is everything after `## [1.0.0]` (optionally followed by a date)
up to the next `## ` heading. Exits non-zero when the version has no section
or the section is empty, so a release can't go out without notes.
"""

import re
import sys


def section(changelog: str, version: str) -> str:
  """The body of the `## [version]` section, without its heading."""
  heading = re.compile(
      r"^## \[" + re.escape(version) + r"\](?:\s.*)?$", re.MULTILINE
  )
  match = heading.search(changelog)
  if not match:
    return ""
  rest = changelog[match.end() :]
  end = re.search(r"^## |^\[[^\]]+\]: ", rest, re.MULTILINE)
  return (rest[: end.start()] if end else rest).strip()


def main(argv: list[str]) -> int:
  if len(argv) != 3:
    print(__doc__, file=sys.stderr)
    return 2
  with open(argv[1], encoding="utf-8") as f:
    body = section(f.read(), argv[2])
  if not body:
    print(
        f"CHANGELOG.md has no notes under '## [{argv[2]}]'. Rename the"
        " Unreleased section to the version before releasing.",
        file=sys.stderr,
    )
    return 1
  print(body)
  return 0


if __name__ == "__main__":
  sys.exit(main(sys.argv))
