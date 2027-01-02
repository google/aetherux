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

"""Partitions `.github/apple_bazel_targets.txt` across parallel CI shards.

On pull requests, `.github/workflows/ci.yml` splits Apple Bazel tests across
three runners so the heaviest suites (`aether_client_macos_test`,
`aether_client_ios_test`, and `aether_render_parity_test`) run in parallel
without contending for the same 3-4 core macOS runner (and the `macos` shard
skips booting an iOS simulator).

Any target not explicitly mapped to `macos` or `ios-sdk` defaults to
`ios-parity-views` so newly added targets are never silently dropped.
"""

from __future__ import annotations

import argparse
from collections.abc import Iterable
import sys

SHARDS = ("macos", "ios-sdk", "ios-parity-views")
DEFAULT_SHARD = "ios-parity-views"

_IOS_SDK_TARGETS = frozenset({
    "//client/ios/harness:aetherux_harness_test",
    "//client/ios/swiftui:aether_a11y_conformance_test",
    "//client/ios/swiftui:aether_client_ios_flat_canvas_test",
    "//client/ios/swiftui:aether_client_ios_test",
    "//client/ios/swiftui:aether_lesson_interaction_test",
    "//client/ios/swiftui:aether_upb_bridge_link_test",
    "//client/ios/swiftui:aether_upb_slice_test",
})


def shard_for_target(target: str) -> str:
  """Returns the shard name that owns `target`."""
  clean = target.strip()
  if clean.endswith("_macos_test"):
    return "macos"
  if clean in _IOS_SDK_TARGETS:
    return "ios-sdk"
  return DEFAULT_SHARD


def filter_targets(targets: Iterable[str], shard: str) -> list[str]:
  """Filters `targets` to those assigned to `shard` (or all when `all`)."""
  if shard != "all" and shard not in SHARDS:
    raise ValueError(f"unknown shard {shard!r}; expected 'all' or {SHARDS}")
  out: list[str] = []
  for raw in targets:
    clean = raw.strip()
    if not clean or clean.startswith("#"):
      continue
    if shard == "all" or shard_for_target(clean) == shard:
      out.append(clean)
  return out


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument(
      "--shard",
      required=True,
      choices=("all", *SHARDS),
      help="Shard name to keep.",
  )
  parser.add_argument(
      "--input",
      required=True,
      help="Path to the newline-delimited target list.",
  )
  parser.add_argument(
      "--output",
      help="Write filtered targets here (may equal --input); else stdout.",
  )
  args = parser.parse_args(argv)

  with open(args.input, encoding="utf-8") as f:
    lines = f.readlines()

  selected = filter_targets(lines, args.shard)
  body = "".join(f"{t}\n" for t in selected)
  if args.output:
    with open(args.output, "w", encoding="utf-8") as f:
      f.write(body)
  else:
    sys.stdout.write(body)
  print(
      f"apple_shards: shard={args.shard} selected {len(selected)} target(s)",
      file=sys.stderr,
  )
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
