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
"""Turns an ART profile dump into the SDK's baseline profile.

Input: the human-readable dump of a JIT profile recorded on ART, as produced by
`pm dump-profiles --dump-classes-and-methods <pkg>` (BaselineProfileAbDriver's
`generated_profile_raw.txt`). Lines look like

  HSPLcom/google/aetherux/render/AetherHostKt;->RenderComposeNode(...)V
  Lcom/google/aetherux/render/StateStore;

Output: the rules for classes the SDK ships (see SDK_PREFIXES), deduplicated
(flags of duplicate method rules are OR-ed), sorted, under a header saying how
the file was made. AndroidX/Compose rules are dropped: those libraries ship
their own profiles, which Bazel and AGP merge into the app anyway.

Usage:
  make_baseline_profile.py generated_profile_raw.txt \
      > ../sdk/src/main/baseline-prof.txt

Only the Python 3 standard library is used.
"""

import argparse
import re
import sys

# Class-descriptor prefixes packaged with the SDK: its own Kotlin sources
# (`com/google/aetherux/render/` and `com/google/aetherux/adapter/`). The test
# harness and runners live in `com/google/aetherux/` itself and are therefore
# excluded.
SDK_PREFIXES = (
    "Lcom/google/aetherux/render/",
    "Lcom/google/aetherux/adapter/",
)

RULE = re.compile(r"^([HSP]*)(L[^;\s]+;.*)$")

# The Kotlin module suffix of `internal` member names and Compose lambda getters
# (`getRawHandle$<module>()J`). The module name depends on the build: the
# monorepo's `<package path>_aether_client_android_sdk`, the open-source Bazel
# build's `aetherux`, and Gradle's `client_android_sdk_<variant>`. Rules keep a
# `*` wildcard in its place (profgen's `*` matches one name part), so the same
# file is effective in every build.
KOTLIN_MODULE_SUFFIX = re.compile(
    r"\$(?:aetherux|\w*_android_sdk(?:_\w+)?)(?=\()"
)

HEADER = """\
# AetherUX Compose SDK baseline profile (ART HRF rules).
#
# GENERATED -- do not edit by hand. Regenerate on the API 34 emulator with:
#
#   bazel test -c opt \\
#     //client/android/compose:aether_baseline_profile_ab \\
#     --test_arg=--instrumentation_options=aether_ab_mode=generate
#   python3 device_benchmark/make_baseline_profile.py \\
#     <undeclared outputs>/generated_profile_raw.txt > sdk/src/main/baseline-prof.txt
#
# Source: the JIT profile of one cold (ClientRenderColdMountBenchmark) and one
# warm (RenderBenchmarkHarness over the 18 golden routes, update scenario on)
# run of the benchmark APK with no AOT code, dumped with
# `pm dump-profiles --dump-classes-and-methods`, filtered to the SDK's classes
# (make_baseline_profile.py SDK_PREFIXES). Kotlin module suffixes of member
# names are `$*` wildcards, since the module name differs between builds.
#
# Consumers: Bazel merges this file into every android_binary that depends on
# :aether_client_android_sdk (android_library.baseline_profiles); AGP packages
# src/main/baseline-prof.txt into the AAR. Either way the rules reach the APK's
# assets/dexopt/baseline.prof, which Play or androidx.profileinstaller installs.
"""


def parse(lines):
  """Returns {rule body: flags} for SDK rules."""
  rules = {}
  for raw in lines:
    # `pm dump-profiles --dump-classes-and-methods` on Android S+ appends
    # inline-cache (`+Lfoo;...` / `+missing_types` / `+megamorphic`) suffixes to
    # method lines; profgen's HRF parser rejects any line containing `+`.
    line = raw.split("+", 1)[0].strip()
    if not line or line.startswith("#"):
      continue
    m = RULE.match(line)
    if not m:
      continue
    flags, body = m.groups()
    if not body.startswith(SDK_PREFIXES):
      continue
    body = KOTLIN_MODULE_SUFFIX.sub("$*", body, count=1)
    merged = set(rules.get(body, "")) | set(flags)
    rules[body] = "".join(f for f in "HSP" if f in merged)
  return rules


def main():
  p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  p.add_argument(
      "dump", help="pm dump-profiles --dump-classes-and-methods output"
  )
  args = p.parse_args()
  with open(args.dump, encoding="utf-8") as f:
    rules = parse(f)
  if not rules:
    raise SystemExit(f"{args.dump}: no SDK rules found")
  methods = sum(1 for b in rules if "->" in b)
  out = [HEADER]
  out.append(f"# {len(rules) - methods} class rules, {methods} method rules.\n")
  for body in sorted(rules):
    out.append(f"{rules[body]}{body}\n")
  sys.stdout.write("".join(out))


if __name__ == "__main__":
  main()
