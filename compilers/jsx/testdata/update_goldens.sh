#!/bin/bash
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


# Regenerates the route goldens from the current compiler and their .textpb
# twins. Run from anywhere inside the workspace. Only when the output
# legitimately changes -- and say why in the commit message.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PKG_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
BAZEL_BIN="${BAZEL:-bazel}"

root="$PKG_DIR"
while [[ ! -f "$root/WORKSPACE" && ! -f "$root/MODULE.bazel" ]]; do
  parent="$(dirname "$root")"
  if [[ "$parent" == "$root" ]]; then
    root="$(cd "$PKG_DIR/../.." && pwd)"
    break
  fi
  root="$parent"
done
cd "$root"

if [[ "$PKG_DIR" == "$root" ]]; then
  PKG=""
else
  PKG="${PKG_DIR#"$root/"}"
fi

# Update mode writes the goldens to the test's undeclared outputs and then
# fails on purpose, so the run is not mistaken for a passing one.
"$BAZEL_BIN" test "//$PKG:aether_compiler_route_test" \
  --test_env=AETHER_UPDATE_GOLDENS=1 --test_output=summary >/dev/null 2>&1 || true
testlogs_dir="$("$BAZEL_BIN" info bazel-testlogs 2>/dev/null || echo "bazel-testlogs")"
outputs="$testlogs_dir/$PKG/aether_compiler_route_test/test.outputs/outputs.zip"
if [[ ! -f "$outputs" ]]; then
  echo "the route test produced no $outputs; run it by hand to see why" >&2
  exit 1
fi
unzip -o -q "$outputs" -d "$PKG/testdata"
"$BAZEL_BIN" run "//$PKG:golden_text" -- --update
echo "goldens and .textpb twins regenerated under $PKG/testdata/golden; review the diff"
