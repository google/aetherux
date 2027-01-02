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

"""Deletes superseded GitHub Actions caches per key prefix on a given ref.

`bazel-contrib/setup-bazel` saves a new hashed cache key whenever inputs change
without removing older keys. Under GitHub's 10 GB per-repository compressed
cache cap, keeping multiple historical copies of `CI-bazel-*` and `CI-apple-*`
forces `trim_bazel_disk_cache.py` to evict the largest live blobs on every run.
Running this after `push` to `main` keeps only the newest entry per prefix.
"""

from __future__ import annotations

import argparse
from collections.abc import Iterable, Mapping, Sequence
import json
import os
import re
import sys
from typing import Any
import urllib.error
import urllib.parse
import urllib.request

_REPO_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
_API_BASE = "https://api.github.com"


def select_caches_to_delete(
    caches: Iterable[Mapping[str, Any]],
    prefixes: Sequence[str],
    ref: str = "refs/heads/main",
    keep: int = 1,
) -> list[dict[str, Any]]:
  """Returns caches matching `ref` and any `prefix` beyond the newest `keep`."""
  if keep < 0:
    raise ValueError(f"keep must be >= 0, got {keep}")
  if not prefixes:
    return []

  ref_caches = [dict(c) for c in caches if c.get("ref") == ref]
  by_id: dict[int, dict[str, Any]] = {}

  for prefix in prefixes:
    matching = [
        c for c in ref_caches if str(c.get("key", "")).startswith(prefix)
    ]
    matching.sort(
        key=lambda c: (str(c.get("created_at", "")), int(c.get("id", 0))),
        reverse=True,
    )
    for stale in matching[keep:]:
      cid = int(stale["id"])
      by_id[cid] = stale

  return sorted(
      by_id.values(),
      key=lambda c: (str(c.get("created_at", "")), int(c.get("id", 0))),
  )


def _api_request(
    url: str, token: str, method: str = "GET"
) -> tuple[int, bytes]:
  req = urllib.request.Request(
      url,
      method=method,
      headers={
          "Accept": "application/vnd.github+json",
          "Authorization": f"Bearer {token}",
          "X-GitHub-Api-Version": "2022-11-28",
      },
  )
  try:
    with urllib.request.urlopen(req, timeout=30) as resp:
      return resp.status, resp.read()
  except urllib.error.HTTPError as err:
    return err.code, err.read()


def list_caches(repo: str, ref: str, token: str) -> list[dict[str, Any]]:
  """Lists all GitHub Actions caches for `repo` on `ref`."""
  all_caches: list[dict[str, Any]] = []
  encoded_ref = urllib.parse.quote(ref, safe="")
  page = 1
  while True:
    url = (
        f"{_API_BASE}/repos/{repo}/actions/caches"
        f"?per_page=100&page={page}&ref={encoded_ref}"
    )
    status, body = _api_request(url, token)
    if status != 200:
      raise RuntimeError(
          f"failed to list caches (HTTP {status}): {body.decode('utf-8', 'replace')[:300]}"
      )
    payload = json.loads(body.decode("utf-8"))
    batch = payload.get("actions_caches") or []
    all_caches.extend(batch)
    if len(batch) < 100:
      break
    page += 1
  return all_caches


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument("--repo", required=True, help="owner/repo slug.")
  parser.add_argument(
      "--ref", default="refs/heads/main", help="Git ref to prune caches on."
  )
  parser.add_argument(
      "--prefix",
      action="append",
      dest="prefixes",
      default=[],
      help="Cache key prefix to prune (may be repeated).",
  )
  parser.add_argument(
      "--keep",
      type=int,
      default=1,
      help="Number of newest caches to keep per prefix.",
  )
  parser.add_argument(
      "--dry-run",
      action="store_true",
      help="Print caches that would be deleted without deleting them.",
  )
  args = parser.parse_args(argv)

  if not _REPO_RE.match(args.repo):
    print(f"prune_gh_caches: invalid repo slug {args.repo!r}", file=sys.stderr)
    return 2

  token = os.environ.get("GH_TOKEN", "").strip()
  if not token:
    print("prune_gh_caches: GH_TOKEN is not set", file=sys.stderr)
    return 2

  caches = list_caches(args.repo, args.ref, token)
  stale = select_caches_to_delete(
      caches, args.prefixes, ref=args.ref, keep=args.keep
  )

  if not stale:
    print(
        f"prune_gh_caches: nothing to delete on {args.ref} "
        f"(inspected {len(caches)} cache(s))"
    )
    return 0

  reclaimed = 0
  mib = 2**20
  for entry in stale:
    cid = int(entry["id"])
    size = int(entry.get("size_in_bytes", 0))
    key = str(entry.get("key", ""))
    if args.dry_run:
      print(f"[dry-run] would delete id={cid} ({size / mib:.1f} MiB) {key}")
      reclaimed += size
      continue
    url = f"{_API_BASE}/repos/{args.repo}/actions/caches/{cid}"
    status, body = _api_request(url, token, method="DELETE")
    if status in (200, 204):
      print(f"deleted id={cid} ({size / mib:.1f} MiB) {key}")
      reclaimed += size
    elif status == 404:
      print(f"already deleted id={cid} {key}")
    else:
      print(
          f"warning: failed to delete id={cid} (HTTP {status}): "
          f"{body.decode('utf-8', 'replace')[:200]}",
          file=sys.stderr,
      )

  verb = "would reclaim" if args.dry_run else "reclaimed"
  print(f"prune_gh_caches: {verb} {reclaimed / mib:.1f} MiB across {len(stale)} cache(s)")
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
