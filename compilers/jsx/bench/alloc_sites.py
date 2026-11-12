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

"""Names the allocation sites `aether_compiler_bench --alloc-sites` records.

    bazel-bin/.../bench/aether_compiler_bench --src <app/src> --alloc-sites >
    stacks.txt
    python3 bench/alloc_sites.py stacks.txt [--depth 2] [--top 60] [--by-fn]

The bench writes one line per distinct allocation stack -- `count bytes
off,off,...`, innermost frame first, offsets into the executable -- because
the standard library's symbolizer cannot see the binary's symbols. This
script symbolizes the offsets with `addr2line` (inlined frames included),
drops the allocator's and the standard library's own frames, and aggregates
the stacks by their innermost `--depth` frames inside `aether_compiler`,
printing a Markdown table sorted by allocation count. `--by-fn` aggregates
by function name only (no line numbers), which groups a function's sites.
"""

import argparse
import collections
import os
import subprocess
import sys

NOISE_PREFIXES = (
    "alloc::",
    "core::",
    "std::",
    "hashbrown::",
    "<alloc::",
    "<core::",
    "<std::",
    "aether_compiler_bench::",
    "<aether_compiler_bench::",
    "__rust_",
    "__rg_",
    "backtrace",
)


def demangled_frames(exe, offsets):
  """{offset: [(function, file:line), ...]} with inlined frames, innermost first."""
  out = subprocess.run(
      ["addr2line", "-e", exe, "-C", "-f", "-i", "-a"]
      + [f"0x{o}" for o in offsets],
      capture_output=True,
      text=True,
      check=True,
  ).stdout.splitlines()
  frames = {}
  current = None
  i = 0
  while i < len(out):
    line = out[i]
    if line.startswith("0x"):
      current = line[2:].lstrip("0") or "0"
      frames[current] = []
      i += 1
      continue
    func, loc = line, out[i + 1] if i + 1 < len(out) else "?"
    frames[current].append((func, loc))
    i += 2
  return frames


def short(func):
  """`aether_compiler::lower::element::Lowerer::text_node` → `element::Lowerer::text_node`."""
  func = func.split("::{{closure}}")[0]
  for prefix in (
      "aether_compiler::lower::",
      "aether_compiler::expr::",
      "aether_compiler::",
  ):
    if func.startswith(prefix):
      return func[len(prefix) :]
  if func.startswith("<aether_compiler::"):
    return func[len("<aether_compiler::") :]
  return func


def short_loc(loc):
  """`.../compilers/jsx/src/lower/element.rs:1302` → `element.rs:1302`."""
  loc = loc.split(" (")[0]
  return os.path.basename(loc)


def main():
  ap = argparse.ArgumentParser(
      description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
  )
  ap.add_argument("stacks")
  ap.add_argument(
      "--depth", type=int, default=2, help="aether_compiler frames per site"
  )
  ap.add_argument("--top", type=int, default=60)
  ap.add_argument(
      "--by-fn", action="store_true", help="aggregate by function, not line"
  )
  args = ap.parse_args()

  exe = None
  rows = []
  with open(args.stacks) as f:
    for line in f:
      if line.startswith("# exe "):
        exe = line[len("# exe ") :].strip()
      elif line.startswith("#") or not line.strip():
        continue
      else:
        count, nbytes, offs = line.split()
        rows.append((int(count), int(nbytes), offs.split(",")))
  if not exe:
    sys.exit("no `# exe` header in the stacks file")

  offsets = sorted({o for _, _, offs in rows for o in offs})
  frames = demangled_frames(exe, offsets)

  sites = collections.defaultdict(lambda: [0, 0])
  total = 0
  for count, nbytes, offs in rows:
    total += count
    chain = []
    for off in offs:
      for func, loc in frames.get(off.lstrip("0") or "0", []):
        if func.startswith(NOISE_PREFIXES) or "aether_compiler" not in func:
          continue
        chain.append(
            short(func) if args.by_fn else f"{short(func)} @ {short_loc(loc)}"
        )
        if len(chain) == args.depth:
          break
      if len(chain) == args.depth:
        break
    key = (
        " <- ".join(chain)
        if chain
        else "(no aether_compiler frame within the captured depth)"
    )
    sites[key][0] += count
    sites[key][1] += nbytes

  ordered = sorted(sites.items(), key=lambda kv: (-kv[1][0], kv[0]))
  print(
      "| allocs | % | KB | site (innermost aether_compiler frame <- caller) |"
  )
  print("|---|---|---|---|")
  for key, (count, nbytes) in ordered[: args.top]:
    print(
        f"| {count} | {100 * count / total:.1f} | {nbytes / 1024:.0f} |"
        f" `{key}` |"
    )
  shown = sum(c for _, (c, _) in ordered[: args.top])
  print(
      f"| **{total}** | | | **all {len(ordered)} sites; the"
      f" {min(args.top, len(ordered))} shown are {100 * shown / total:.0f}"
      " %** |"
  )


if __name__ == "__main__":
  main()
