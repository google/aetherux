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

"""Runs the JSX compiler benchmark and renders the results table.

Four measurements over the numbered tutorial routes of the reference
application (`apps/aetherux/src/jsx/NN_*.tsx`):

  Aether, warm   aether_compiler_bench: whole `compile` calls in-process,
                 --iterations rounds after --warmup untimed ones.
  Aether, cold   aether_compiler_cli once per route: process start, preload,
                 compile, write; wall time of the whole process, plus the
                 compile-only figure the CLI prints.
  TS, warm       transpile_bench.cjs: `ts.transpileModule` in-process, same
                 rounds and interleaving.
  TS, cold       `node transpile_bench.cjs --once`: process start, loading
                 typescript.js, one transpile; wall time of the whole process.

Warm and cold are reported separately and are not comparable with each other.
The TypeScript column is a lower bound for a Node pipeline (one file, no type
check, no bundling, JS text out); the Aether columns include lowering to the
layout protocol and serializing it. See README.md for the methodology and the
committed results.

Only optimized binaries are reported: a fastbuild or debug build of the Rust
side measures the optimizer's absence, not the compiler, and is refused unless
--allow-unoptimized is given, in which case every row is marked as such.

Usage (from anywhere; paths default to the checkout this script lives in):

  bazel build -c opt //compilers/jsx/bench:aether_compiler_bench \
                     //compilers/jsx:aether_compiler_cli
  python3 compilers/jsx/bench/run.py [--iterations 200] [--cold-runs 10] \
      [--phases] [--markdown-out results.md] [--json-out results.json]

--phases takes the warm samples through `compile_with_timings` and adds a
second table: the median of every compiler phase per route, so a change in
the whole-call figure can be attributed to parse, semantic, lowering,
serialization or the compile thread.
"""

import argparse
import datetime
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
ROUTE_RE = re.compile(r"^\d\d_.*\.tsx$")
TYPESCRIPT_JS = os.path.join(
    "node_modules", "typescript", "lib", "typescript.js"
)


def workspace_root_and_prefix():
  """The enclosing workspace root and the project's path inside it.

  The project ships its own WORKSPACE for the open-source layout, so the walk
  starts one directory above it: an ancestor with a WORKSPACE or MODULE.bazel
  makes the project a sub-tree with a path prefix; none makes the
  project the workspace and the prefix empty.
  """
  parent = os.path.dirname(PROJECT_ROOT)
  cur = parent
  while True:
    if os.path.isfile(os.path.join(cur, "WORKSPACE")) or os.path.isfile(
        os.path.join(cur, "MODULE.bazel")
    ):
      return cur, os.path.relpath(PROJECT_ROOT, cur)
    nxt = os.path.dirname(cur)
    if nxt == cur:
      return PROJECT_ROOT, ""
    cur = nxt


def find_binary(explicit, relative_to_project, cargo_name):
  """First existing candidate for a built binary, optimized outputs first."""
  if explicit:
    if not os.path.isfile(explicit):
      sys.exit(f"{explicit} does not exist")
    return explicit
  ws_root, prefix = workspace_root_and_prefix()
  rel = (
      os.path.join(prefix, relative_to_project)
      if prefix
      else relative_to_project
  )
  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(PROJECT_ROOT, "bazel-bin")
  )
  candidates = [
      os.path.join(out_root, relative_to_project),
      os.path.join(ws_root, "bazel-out", "k8-opt", "bin", rel),
      os.path.join(ws_root, "bazel-bin", rel),
      os.path.join(PROJECT_ROOT, "target", "release", cargo_name),
  ]
  for candidate in candidates:
    if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
      return candidate
  sys.exit(
      "no built binary found; looked at:\n  "
      + "\n  ".join(candidates)
      + "\nbuild with `bazel build -c opt` (see --help)"
  )


def is_optimized(binary):
  real = os.path.realpath(binary)
  return bool(re.search(r"/k8-opt[^/]*/", real)) or "/target/release/" in real


def find_typescript(explicit):
  """--typescript, else $AETHER_TYPESCRIPT, else an installed node_modules."""
  explicit = explicit or os.environ.get("AETHER_TYPESCRIPT")
  if explicit:
    if not os.path.isfile(explicit):
      sys.exit(f"{explicit} does not exist")
    return explicit
  ws_root, _ = workspace_root_and_prefix()
  candidates = [os.path.join(PROJECT_ROOT, TYPESCRIPT_JS)]
  if ws_root != PROJECT_ROOT:
    candidates.append(os.path.join(ws_root, TYPESCRIPT_JS))
  for candidate in candidates:
    if os.path.isfile(candidate):
      return candidate
  return None


def routes_in(routes_dir, route_filter):
  names = sorted(n for n in os.listdir(routes_dir) if ROUTE_RE.match(n))
  if route_filter:
    names = [n for n in names if route_filter in n]
  if not names:
    sys.exit(f"no NN_*.tsx routes under {routes_dir}")
  return [os.path.join(routes_dir, n) for n in names]


def run_json(cmd, cwd):
  proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
  if proc.returncode != 0:
    sys.exit(f"{' '.join(cmd)} failed ({proc.returncode}):\n{proc.stderr}")
  return json.loads(proc.stdout)


def timed_process(cmd, cwd):
  """Wall time of one whole process in microseconds, with its stdout."""
  start = time.perf_counter()
  proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
  elapsed_us = int((time.perf_counter() - start) * 1_000_000)
  if proc.returncode != 0:
    sys.exit(f"{' '.join(cmd)} failed ({proc.returncode}):\n{proc.stderr}")
  return elapsed_us, proc.stdout


def median(values):
  return int(statistics.median(values)) if values else 0


def cold_rust(cli, routes, src, runs, workdir):
  """Per route: wall time of the CLI process and the compile time it prints."""
  results = {}
  out_pb = os.path.join(workdir, "cold.pb")
  for route in routes:
    cmd = [
        cli,
        "--input",
        route,
        "--output",
        out_pb,
        "--resolve-dir",
        src,
        "--profile",
        "parity",
        "--scripting",
        "enabled",
    ]
    mock = route[: -len(".tsx")] + ".mock.json"
    if os.path.isfile(mock):
      cmd += ["--state", mock]
    walls, compiles = [], []
    for _ in range(runs):
      wall_us, stdout = timed_process(cmd, PROJECT_ROOT)
      match = re.search(r"Compile latency: (\d+) us", stdout)
      walls.append(wall_us)
      compiles.append(int(match.group(1)) if match else 0)
    results[os.path.basename(route)[: -len(".tsx")]] = {
        "wall_median_us": median(walls),
        "compile_median_us": median(compiles),
        "runs": runs,
    }
  return results


def cold_node(node, script, typescript, routes, runs):
  results = {}
  for route in routes:
    cmd = [node, script, "--typescript", typescript, "--once", route]
    walls, transpiles = [], []
    for _ in range(runs):
      wall_us, stdout = timed_process(cmd, PROJECT_ROOT)
      walls.append(wall_us)
      transpiles.append(int(json.loads(stdout)["us"]))
    results[os.path.basename(route)[: -len(".tsx")]] = {
        "wall_median_us": median(walls),
        "transpile_median_us": median(transpiles),
        "runs": runs,
    }
  return results


def cpu_model():
  try:
    with open("/proc/cpuinfo", encoding="utf-8") as f:
      for line in f:
        if line.startswith("model name"):
          return line.split(":", 1)[1].strip()
  except OSError:
    pass
  return platform.processor() or "unknown"


def ms(us):
  return f"{us / 1000:.2f}"


def render_markdown(report):
  rust = {r["name"]: r for r in report["rust_warm"]["routes"]}
  node_warm = report.get("node_warm")
  ts_rows = {r["name"]: r for r in node_warm["routes"]} if node_warm else {}
  cold_r = report["rust_cold"]
  cold_n = report.get("node_cold") or {}
  env = report["environment"]
  flag = " *(unoptimized — do not quote)*" if not env["rust_optimized"] else ""

  lines = []
  lines.append(
      f"Measured {env['date_utc']} on {env['cpu']} ({env['cores']} cores, "
      f"{env['os']}); Rust binaries from `{env['rust_config']}`{flag}; "
      + (
          f"Node {env['node_version']}, TypeScript"
          f" {env['typescript_version']}; "
          if node_warm
          else "TypeScript baseline not run; "
      )
      + f"warm = {report['iterations']} rounds after {report['warmup']}"
      " untimed, "
      f"cold = median of {report['cold_runs']} process launches."
  )
  lines.append("")
  head = ["Route", "Source", "Aether warm median", "p95"]
  if node_warm:
    head += ["`transpileModule` warm median", "p95", "TS ÷ Aether"]
  head += ["Aether cold (process / compile)"]
  if cold_n:
    head += ["`node` + TS cold (process / transpile)"]
  lines.append("| " + " | ".join(head) + " |")
  lines.append("|" + "---|" * len(head))
  for name, r in rust.items():
    row = [
        name,
        f"{r['source_bytes'] / 1024:.1f} KB",
        f"{ms(r['median_us'])} ms",
        f"{ms(r['p95_us'])} ms",
    ]
    if node_warm:
      t = ts_rows[name]
      ratio = t["median_us"] / r["median_us"] if r["median_us"] else 0
      row += [
          f"{ms(t['median_us'])} ms",
          f"{ms(t['p95_us'])} ms",
          f"{ratio:.1f}×",
      ]
    c = cold_r[name]
    row += [f"{ms(c['wall_median_us'])} / {ms(c['compile_median_us'])} ms"]
    if cold_n:
      n = cold_n[name]
      row += [f"{ms(n['wall_median_us'])} / {ms(n['transpile_median_us'])} ms"]
    lines.append("| " + " | ".join(row) + " |")

  all_r = report["rust_warm"]["all_routes"]
  total_src = sum(r["source_bytes"] for r in rust.values())
  row = [
      f"**all {len(rust)} routes, one round**",
      f"{total_src / 1024:.1f} KB",
      f"**{ms(all_r['median_us'])} ms**",
      f"{ms(all_r['p95_us'])} ms",
  ]
  if node_warm:
    all_t = node_warm["all_routes"]
    ratio = all_t["median_us"] / all_r["median_us"] if all_r["median_us"] else 0
    row += [
        f"**{ms(all_t['median_us'])} ms**",
        f"{ms(all_t['p95_us'])} ms",
        f"**{ratio:.1f}×**",
    ]
  row += [
      f"{ms(sum(c['wall_median_us'] for c in cold_r.values()))} / "
      f"{ms(sum(c['compile_median_us'] for c in cold_r.values()))} ms"
  ]
  if cold_n:
    row += [
        f"{ms(sum(n['wall_median_us'] for n in cold_n.values()))} / "
        f"{ms(sum(n['transpile_median_us'] for n in cold_n.values()))} ms"
    ]
  lines.append("| " + " | ".join(row) + " |")
  if report["rust_warm"].get("phases"):
    lines.append("")
    lines.append(render_phases(report["rust_warm"]))
  return "\n".join(lines) + "\n"


PHASES = [
    "parse",
    "limits",
    "semantic",
    "modules",
    "lower",
    "script",
    "finish",
    "serialize",
    "thread",
]


def allocation_cells(r):
  """The two allocation columns of a warm row, when the binary reports them."""
  if "allocations" not in r:
    return []
  return [str(r["allocations"]), f"{r['allocated_bytes'] / 1024:.0f}"]


def render_phases(rust_warm):
  """The per-phase table: median microseconds of each phase, per route and for one round of all routes,

  and the Rust-side heap allocations of one compile (count and KB), which have
  no noise.
  """
  lines = [
      (
          "Phase medians in µs (each row is one route's compile; the phases of"
          " one sample sum to its whole-call time up to clock granularity);"
          " allocations = Rust heap allocations of one compile (count, KB"
          " requested), exact:"
      ),
      "",
  ]
  with_allocs = "allocations" in rust_warm["all_routes"]
  head = (
      ["Route", "whole call"]
      + PHASES
      + (["allocs", "alloc KB"] if with_allocs else [])
  )
  lines.append("| " + " | ".join(head) + " |")
  lines.append("|" + "---|" * len(head))
  for r in rust_warm["routes"]:
    p = r["phases_median_us"]
    lines.append(
        "| "
        + " | ".join(
            [r["name"], str(r["median_us"])]
            + [str(p[k]) for k in PHASES]
            + allocation_cells(r)
        )
        + " |"
    )
  a = rust_warm["all_routes"]
  p = a["phases_median_us"]
  lines.append(
      "| "
      + " | ".join(
          [
              f"**all {len(rust_warm['routes'])} routes, one round**",
              f"**{a['median_us']}**",
          ]
          + [str(p[k]) for k in PHASES]
          + allocation_cells(a)
      )
      + " |"
  )
  return "\n".join(lines)


def main():
  parser = argparse.ArgumentParser(
      description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
  )
  parser.add_argument(
      "--src",
      default=os.path.join(PROJECT_ROOT, "apps", "aetherux", "src"),
      help=(
          "application source root (resolve_dir); routes are its jsx/"
          " subdirectory"
      ),
  )
  parser.add_argument(
      "--routes-dir", default=None, help="override the routes directory"
  )
  parser.add_argument(
      "--filter", default=None, help="only routes whose file name contains this"
  )
  parser.add_argument("--iterations", type=int, default=200)
  parser.add_argument("--warmup", type=int, default=20)
  parser.add_argument("--cold-runs", type=int, default=10)
  parser.add_argument(
      "--bench-bin", default=None, help="path to aether_compiler_bench"
  )
  parser.add_argument(
      "--cli-bin", default=None, help="path to aether_compiler_cli"
  )
  parser.add_argument("--node", default="node")
  parser.add_argument(
      "--typescript",
      default=None,
      help=(
          "path to typescript.js (default: $AETHER_TYPESCRIPT, else"
          " node_modules/typescript in the project or its workspace)"
      ),
  )
  parser.add_argument(
      "--skip-node", action="store_true", help="measure the Rust side only"
  )
  parser.add_argument(
      "--allow-unoptimized",
      action="store_true",
      help=(
          "run against a non-opt Rust build (rows are marked; never publish"
          " these)"
      ),
  )
  parser.add_argument(
      "--phases",
      action="store_true",
      help=(
          "also report the median of every compiler phase per route"
          " (compile_with_timings)"
      ),
  )
  parser.add_argument("--json-out", default=None)
  parser.add_argument("--markdown-out", default=None)
  args = parser.parse_args()

  src = os.path.abspath(args.src)
  routes_dir = (
      os.path.abspath(args.routes_dir)
      if args.routes_dir
      else os.path.join(src, "jsx")
  )
  routes = routes_in(routes_dir, args.filter)

  bench = find_binary(
      args.bench_bin,
      "compilers/jsx/bench/aether_compiler_bench",
      "aether_compiler_bench",
  )
  cli = find_binary(
      args.cli_bin, "compilers/jsx/aether_compiler_cli", "aether_compiler_cli"
  )
  optimized = is_optimized(bench) and is_optimized(cli)
  if not optimized and not args.allow_unoptimized:
    sys.exit(
        "the Rust binaries are not an optimized build:\n "
        f" {os.path.realpath(bench)}\n  {os.path.realpath(cli)}\nrebuild with"
        " `bazel build -c opt …` (or pass --allow-unoptimized to measure"
        " anyway; such numbers must not be published)"
    )

  node = None
  typescript = None
  if not args.skip_node:
    node = shutil.which(args.node)
    typescript = find_typescript(args.typescript)
    if node is None:
      print(
          "node is not on PATH; skipping the TypeScript baseline (--skip-node"
          " to silence)",
          file=sys.stderr,
      )
    elif typescript is None:
      print(
          "typescript.js not found; skipping the TypeScript baseline"
          " (--typescript to point at one)",
          file=sys.stderr,
      )
      node = None

  print(f"routes: {len(routes)} under {routes_dir}", file=sys.stderr)
  print(f"aether_compiler_bench: {bench}", file=sys.stderr)
  print(f"aether_compiler_cli:   {cli}", file=sys.stderr)
  if node:
    print(f"node: {node}\ntypescript: {typescript}", file=sys.stderr)

  print("Aether warm …", file=sys.stderr)
  rust_warm_cmd = [
      bench,
      "--src",
      src,
      "--routes",
      routes_dir,
      "--iterations",
      str(args.iterations),
      "--warmup",
      str(args.warmup),
  ]
  if args.filter:
    rust_warm_cmd += ["--filter", args.filter]
  if args.phases:
    rust_warm_cmd.append("--phases")
  rust_warm = run_json(rust_warm_cmd, PROJECT_ROOT)

  print("Aether cold …", file=sys.stderr)
  with tempfile.TemporaryDirectory(prefix="aether_bench_") as workdir:
    rust_cold = cold_rust(cli, routes, src, args.cold_runs, workdir)

  node_warm = node_cold = None
  if node:
    script = os.path.join(HERE, "transpile_bench.cjs")
    print("TypeScript warm …", file=sys.stderr)
    node_warm_cmd = [
        node,
        script,
        "--typescript",
        typescript,
        "--routes",
        routes_dir,
        "--iterations",
        str(args.iterations),
        "--warmup",
        str(args.warmup),
    ]
    if args.filter:
      node_warm_cmd += ["--filter", args.filter]
    node_warm = run_json(node_warm_cmd, PROJECT_ROOT)
    print("TypeScript cold …", file=sys.stderr)
    node_cold = cold_node(node, script, typescript, routes, args.cold_runs)

  report = {
      "environment": {
          "date_utc": (
              datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
          ),
          "cpu": cpu_model(),
          "cores": os.cpu_count(),
          "os": f"{platform.system()} {platform.release()}",
          "rust_bench": os.path.realpath(bench),
          "rust_cli": os.path.realpath(cli),
          "rust_config": (
              re.search(r"/(k8-[^/]+)/", os.path.realpath(bench))
              or [None, "cargo release"]
          )[1],
          "rust_optimized": optimized,
          "node_version": node_warm["node_version"] if node_warm else None,
          "typescript_version": (
              node_warm["typescript_version"] if node_warm else None
          ),
      },
      "iterations": args.iterations,
      "warmup": args.warmup,
      "cold_runs": args.cold_runs,
      "rust_warm": rust_warm,
      "rust_cold": rust_cold,
      "node_warm": node_warm,
      "node_cold": node_cold,
  }
  markdown = render_markdown(report)
  sys.stdout.write(markdown)
  if args.markdown_out:
    with open(args.markdown_out, "w", encoding="utf-8") as f:
      f.write(markdown)
  if args.json_out:
    with open(args.json_out, "w", encoding="utf-8") as f:
      json.dump(report, f, indent=2)


if __name__ == "__main__":
  main()
