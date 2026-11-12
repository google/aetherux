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

"""AetherUX Route Transcoding & SSR Telemetry Benchmark Suite.

Uses the high-performance native Rust benchmark runner (aether_bench) to query
live or local AetherUX server endpoints and measure:
- Compilation latency (x-compile-time-us / Server-Timing)
- Cache tiers (Cold / Warm / Memory)
- Wire payload sizes (.pb and HTML)
- End-to-end response time across all 17 tutorial & reference routes.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys

ROUTES = [
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
]


def find_or_build_native_runner() -> str:
  """Locate or build the native aether_bench binary."""
  project_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
  curr = project_root
  ws_root = None
  while curr and curr != "/":
    if os.path.isfile(os.path.join(curr, "WORKSPACE")) or os.path.isfile(
        os.path.join(curr, "MODULE.bazel")
    ):
      ws_root = curr
      break
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent

  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin")
  )
  candidate_paths = [
      os.path.join(out_root, "tools", "aether_bench"),
  ]
  if ws_root:
    rel_path = os.path.relpath(project_root, ws_root)
    candidate_paths.append(
        os.path.join(ws_root, "bazel-bin", rel_path, "tools", "aether_bench")
    )
  candidate_paths.append(os.path.join(os.path.dirname(__file__), "aether_bench"))

  for p in candidate_paths:
    if os.path.isfile(p) and os.access(p, os.X_OK):
      return p

  which_path = shutil.which("aether_bench")
  if which_path:
    return which_path

  raise RuntimeError(
      "Could not find native aether_bench binary. "
      "Run: cargo build --release --bin aether_bench or bazel build //tools:aether_bench"
  )


def main():
  parser = argparse.ArgumentParser(
      description="AetherUX Route Transcoding & SSR Telemetry Benchmark Suite"
  )
  parser.add_argument(
      "--host", default="http://localhost:8080", help="Aether server URL"
  )
  parser.add_argument(
      "-n",
      "--iterations",
      type=int,
      default=10,
      help="Iterations per route (default: 10)",
  )
  parser.add_argument(
      "--force-recompile",
      choices=["true", "false", "cold", "warm", "off"],
      default="true",
      help="Force recompile mode (true/false) (default: true)",
  )
  parser.add_argument(
      "--client-cache",
      choices=["auto", "warm", "cold"],
      default="auto",
      help="Client micro-runtime caching mode (auto/warm/cold) (default: auto)",
  )
  parser.add_argument(
      "--route",
      help="Benchmark a specific route (e.g. 01_layout_fundamentals)",
  )
  parser.add_argument("--json", action="store_true", help="Output raw JSON format")
  args = parser.parse_args()

  native_bin = find_or_build_native_runner()
  host = args.host.rstrip("/")

  cmd = [
      native_bin,
      f"--host={host}",
      f"--iterations={args.iterations}",
      f"--force-recompile={args.force_recompile}",
      f"--client-cache={args.client_cache}",
      "--json",
  ]
  if args.route:
    cmd.append(f"--route={args.route}")

  proc = subprocess.run(cmd, capture_output=True, text=True)
  if proc.returncode != 0:
    print(f"Error running benchmark: {proc.stderr}", file=sys.stderr)
    sys.exit(proc.returncode)

  results = json.loads(proc.stdout)
  if args.json:
    print(json.dumps(results, indent=2))
    return

  print(
      f"\n======================================================================================================================="
  )
  print(
      f" 🚀 AetherUX Server Telemetry & SSR Benchmark (Host: {host}, Mode:"
      f" {args.force_recompile}, ClientCache: {args.client_cache},"
      f" N={args.iterations})"
  )
  print(
      f"======================================================================================================================="
  )
  print(
      f"{'Route':<26} | {'HTML Size':<9} | {'PB Size':<7} | {'Disk IO':<9} |"
      f" {'JIT Compile':<11} | {'Web SSR':<9} | {'Resolve':<8} | {'Total E2E':<10} | {'Cache Tier'}"
  )
  print(
      "-" * 27
      + "+"
      + "-" * 11
      + "+"
      + "-" * 9
      + "+"
      + "-" * 11
      + "+"
      + "-" * 13
      + "+"
      + "-" * 11
      + "+"
      + "-" * 10
      + "+"
      + "-" * 12
      + "+"
      + "-" * 14
  )

  for res in results:
    print(
        f"{res['route']:<26} | {res['html_bytes']:>7,} B |"
        f" {res['pb_bytes']:>5,} B | {res['io_avg_ms']:>6.2f} ms |"
        f" {res['compile_avg_ms']:>8.2f} ms | {res['ssr_avg_ms']:>6.2f} ms |"
        f" {res['resolve_avg_ms']:>5.2f} ms | {res['e2e_avg_ms']:>7.2f} ms |"
        f" {res['cache_tier']}"
    )

  if results:
    avg_html = statistics.mean([r["html_bytes"] for r in results])
    avg_pb = statistics.mean([r["pb_bytes"] for r in results])
    avg_io = statistics.mean([r["io_avg_ms"] for r in results])
    avg_compile = statistics.mean([r["compile_avg_ms"] for r in results])
    avg_ssr = statistics.mean([r["ssr_avg_ms"] for r in results])
    avg_resolve = statistics.mean([r["resolve_avg_ms"] for r in results])
    avg_e2e = statistics.mean([r["e2e_avg_ms"] for r in results])

    print("=" * 119)
    print(
        f"{'AVERAGE across routes':<26} | {int(avg_html):>7,} B |"
        f" {int(avg_pb):>5,} B | {avg_io:>6.2f} ms | {avg_compile:>8.2f} ms |"
        f" {avg_ssr:>6.2f} ms | {avg_resolve:>5.2f} ms | {avg_e2e:>7.2f} ms |"
    )
    print("=" * 119)


if __name__ == "__main__":
  main()
