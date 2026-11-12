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
"""Compares AetherUX Client Render benchmark JSON files (Android or iOS).

Both clients emit the same schema (`platform` = "android" | "ios"):

  {
    "platform": ..., "note": ..., "iterations": {...},
    "routes": [
      {"route": str, "nodes": int, "layoutNodes": int,
       "parseUs": {"p50", "p90"}, "composeUs": {"p50", "p90"},
       "composeMinusBaselineUs": {"p50"}, "totalUs": {"p50", "p90"},
       "updateUs": {"p50", "p90"} | null, ...},
      ...],
    "suite": {"totalUs": {"median", "mean", "sum"}, "composeUs": {...}, ...}
  }

Usage:

  # One run per side: A = first file, every further file is compared to A.
  bench_compare.py base.json new.json [new2.json ...]

  # Several runs per side: the per-metric median across runs is compared, and
  # a delta smaller than the run-to-run spread (max - min across runs, the
  # larger of the two sides) is flagged as "noise".
  bench_compare.py --a a1.json a2.json a3.json --b b1.json b2.json b3.json

  # Noise floor of a single configuration: run1 vs run2.
  bench_compare.py run1.json run2.json

Options:
  --metrics parseUs,composeUs,...   per-route metrics to show (default below)
  --stat p50|p90                    per-route statistic (default p50)
  --suite-only                      print only the suite section

Only the Python 3 standard library is used.
"""

import argparse
import json
import statistics
import sys

DEFAULT_METRICS = (
    "parseUs",
    "composeUs",
    "composeMinusBaselineUs",
    "totalUs",
    "updateUs",
)
SUITE_METRICS = (
    "parseUs",
    "composeUs",
    "composeMinusBaselineUs",
    "totalUs",
    "drawUs",
    "updateUs",
)
SUITE_AGGREGATES = ("median", "mean", "sum")


def load(path):
  with open(path, encoding="utf-8") as f:
    data = json.load(f)
  if "routes" not in data:
    raise SystemExit(f"{path}: not a benchmark JSON (no 'routes')")
  return data


def route_value(run, route, metric, stat):
  """Returns run[route][metric][stat] or None."""
  for r in run.get("routes", []):
    if r.get("route") == route:
      m = r.get(metric)
      if isinstance(m, dict):
        v = m.get(stat)
        return float(v) if isinstance(v, (int, float)) else None
      return None
  return None


def suite_value(run, metric, agg):
  m = run.get("suite", {}).get(metric)
  if isinstance(m, dict):
    v = m.get(agg)
    return float(v) if isinstance(v, (int, float)) else None
  return None


def summarize(values):
  """(median, spread) over the non-None values, or (None, None)."""
  vals = [v for v in values if v is not None]
  if not vals:
    return None, None
  return (
      statistics.median(vals),
      (max(vals) - min(vals)) if len(vals) > 1 else None,
  )


def fmt_num(v):
  if v is None:
    return "-"
  if abs(v) >= 100:
    return f"{v:,.0f}"
  return f"{v:.1f}"


def compare_row(label, a_vals, b_vals):
  a, a_spread = summarize(a_vals)
  b, b_spread = summarize(b_vals)
  if a is None or b is None:
    return [label, fmt_num(a), fmt_num(b), "-", "-", ""]
  delta = b - a
  pct = (delta / a * 100.0) if a else float("nan")
  spreads = [s for s in (a_spread, b_spread) if s is not None]
  flag = ""
  if spreads:
    noise = max(spreads)
    flag = (
        "noise" if abs(delta) <= noise else ("WORSE" if delta > 0 else "better")
    )
  return [label, fmt_num(a), fmt_num(b), f"{delta:+,.0f}", f"{pct:+.1f}%", flag]


def print_table(title, header, rows):
  print(f"\n== {title} ==")
  widths = [
      max(len(str(r[i])) for r in [header] + rows) for i in range(len(header))
  ]
  line = "  ".join(
      str(h).ljust(widths[i]) if i == 0 else str(h).rjust(widths[i])
      for i, h in enumerate(header)
  )
  print(line)
  print("-" * len(line))
  for r in rows:
    print(
        "  ".join(
            str(c).ljust(widths[i]) if i == 0 else str(c).rjust(widths[i])
            for i, c in enumerate(r)
        )
    )


def describe(runs):
  plats = sorted({r.get("platform", "?") for r in runs})
  notes = sorted({r.get("note", "") for r in runs if r.get("note")})
  s = f"{len(runs)} run(s), platform={'/'.join(plats)}"
  if notes:
    s += f", note={'; '.join(notes)}"
  return s


def compare(a_runs, b_runs, metrics, stat, suite_only):
  print(f"A: {describe(a_runs)}")
  print(f"B: {describe(b_runs)}")
  multi = len(a_runs) > 1 or len(b_runs) > 1
  if multi:
    print(
        "Values are medians across runs; 'noise' = |delta| <= run-to-run "
        "spread (max-min) of either side."
    )
  header = ["metric", "A", "B", "delta", "delta%", "flag"]

  if not suite_only:
    routes = []
    for run in a_runs + b_runs:
      for r in run.get("routes", []):
        if r.get("route") not in routes:
          routes.append(r.get("route"))
    for metric in metrics:
      rows = []
      for route in routes:
        rows.append(
            compare_row(
                route,
                [route_value(x, route, metric, stat) for x in a_runs],
                [route_value(x, route, metric, stat) for x in b_runs],
            )
        )
      if any(r[1] != "-" or r[2] != "-" for r in rows):
        print_table(
            f"{metric}.{stat} per route (us)", ["route"] + header[1:], rows
        )
        pcts = [
            abs(float(r[4].rstrip("%")))
            for r in rows
            if r[4] not in ("-", "nan%", "+nan%")
        ]
        if pcts:
          print(
              f"|delta%| across routes: median={statistics.median(pcts):.1f}% "
              f"max={max(pcts):.1f}%"
          )

  rows = []
  for metric in SUITE_METRICS:
    for agg in SUITE_AGGREGATES:
      a_vals = [suite_value(x, metric, agg) for x in a_runs]
      b_vals = [suite_value(x, metric, agg) for x in b_runs]
      if all(v is None for v in a_vals + b_vals):
        continue
      rows.append(compare_row(f"{metric}.{agg}", a_vals, b_vals))
  print_table("suite (us, over per-route p50)", header, rows)


def main(argv):
  p = argparse.ArgumentParser(
      description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
  )
  p.add_argument("files", nargs="*", help="A.json B.json [C.json ...]")
  p.add_argument("--a", nargs="+", default=[], help="runs of side A")
  p.add_argument("--b", nargs="+", default=[], help="runs of side B")
  p.add_argument("--metrics", default=",".join(DEFAULT_METRICS))
  p.add_argument("--stat", default="p50", choices=("p50", "p90"))
  p.add_argument("--suite-only", action="store_true")
  args = p.parse_args(argv)
  metrics = [m for m in args.metrics.split(",") if m]

  if args.a or args.b:
    if not (args.a and args.b) or args.files:
      p.error("use either positional files or both --a and --b")
    compare(
        [load(f) for f in args.a],
        [load(f) for f in args.b],
        metrics,
        args.stat,
        args.suite_only,
    )
    return 0

  if len(args.files) < 2:
    p.error("need at least two JSON files")
  base = load(args.files[0])
  for other in args.files[1:]:
    print(f"\n######## {args.files[0]}  vs  {other}")
    compare([base], [load(other)], metrics, args.stat, args.suite_only)
  return 0


if __name__ == "__main__":
  sys.exit(main(sys.argv[1:]))
