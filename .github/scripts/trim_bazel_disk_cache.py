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

"""Trims a Bazel disk cache to a size budget without evicting base libraries.

  python3 .github/scripts/trim_bazel_disk_cache.py "$HOME/.cache/bazel-disk" 6

A cold build writes ~18 GiB uncompressed to the disk cache. Sorting everything
by oldest mtime first deletes the foundational third-party compilations
(protobuf, upb, heavy Rust crates) that built at the start of the run and keeps
the huge linked test binaries and archives from the end, collapsing the next
run's cache hit rate to near zero.

Instead, this script:
  1. Keeps `ac/` (action cache metadata: tiny, ~tens of MiB total).
  2. Evicts stale `cas/` blobs untouched in the current run (`mtime` more than
     `--stale-hours` older than the newest file in the cache), oldest first.
  3. If the cache is still over budget, evicts the largest remaining `cas/`
     blobs first (50-160 MiB linked test binaries, static archives, and
     generated caches that take seconds to relink), preserving all the smaller
     compiled `.o`, `.rlib`, `.rmeta`, and `.jar` artifacts that take tens of
     minutes to rebuild.
"""

from __future__ import annotations

import argparse
import os
import sys


def _is_ac_entry(root: str, path: str) -> bool:
  rel = os.path.relpath(path, root)
  parts = rel.split(os.sep)
  return bool(parts) and parts[0] == "ac"


def trim_disk_cache(
    root: str,
    limit_gib: float,
    stale_age_seconds: float = 7200.0,
) -> dict[str, int]:
  """Trims `root` to `limit_gib` GiB and returns byte/file counters."""
  if not os.path.isdir(root):
    return {
        "before_bytes": 0,
        "after_bytes": 0,
        "ac_bytes": 0,
        "removed_stale": 0,
        "removed_largest": 0,
    }

  limit_bytes = int(limit_gib * (2**30))
  ac_bytes = 0
  cas_files: list[tuple[float, int, str]] = []
  newest_mtime = 0.0

  for dirpath, _, names in os.walk(root):
    for name in names:
      path = os.path.join(dirpath, name)
      try:
        st = os.lstat(path)
      except OSError:
        continue
      if st.st_mtime > newest_mtime:
        newest_mtime = st.st_mtime
      if _is_ac_entry(root, path):
        ac_bytes += st.st_size
      else:
        cas_files.append((st.st_mtime, st.st_size, path))

  before_bytes = ac_bytes + sum(size for _, size, _ in cas_files)
  total = before_bytes
  removed_stale = 0
  removed_largest = 0

  if total > limit_bytes:
    stale_cutoff = newest_mtime - stale_age_seconds
    stale = [f for f in cas_files if f[0] < stale_cutoff]
    fresh = [f for f in cas_files if f[0] >= stale_cutoff]

    # Tier 1: drop stale entries from previous runs, oldest first.
    for _, size, path in sorted(stale, key=lambda item: (item[0], -item[1])):
      if total <= limit_bytes:
        break
      try:
        os.remove(path)
        total -= size
        removed_stale += 1
      except OSError:
        pass

    # Tier 2: if the current run alone exceeds the budget, drop the largest
    # CAS blobs first (linked binaries/archives) so foundational compiled
    # objects and libraries stay cached.
    if total > limit_bytes:
      for _, size, path in sorted(fresh, key=lambda item: (-item[1], item[0])):
        if total <= limit_bytes:
          break
        try:
          os.remove(path)
          total -= size
          removed_largest += 1
        except OSError:
          pass

  return {
      "before_bytes": before_bytes,
      "after_bytes": total,
      "ac_bytes": ac_bytes,
      "removed_stale": removed_stale,
      "removed_largest": removed_largest,
  }


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument("cache_dir", help="Path to Bazel's disk cache directory.")
  parser.add_argument("limit_gib", type=float, help="Target max size in GiB.")
  parser.add_argument(
      "--stale-hours",
      type=float,
      default=2.0,
      help="Age relative to newest entry treated as stale from an older run.",
  )
  args = parser.parse_args(argv)

  stats = trim_disk_cache(
      args.cache_dir,
      args.limit_gib,
      stale_age_seconds=args.stale_hours * 3600.0,
  )
  gib = 2**30
  mib = 2**20
  print(
      f"Disk cache: {stats['before_bytes'] / gib:.2f} GiB -> "
      f"{stats['after_bytes'] / gib:.2f} GiB "
      f"(removed {stats['removed_stale']} stale + "
      f"{stats['removed_largest']} largest cas blobs; "
      f"ac kept: {stats['ac_bytes'] / mib:.1f} MiB)"
  )
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
