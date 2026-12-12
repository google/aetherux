#!/usr/bin/env bash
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

# Runs the Bazel tests CI's pull-request job runs for this branch: the targets
# reverse-dependent on the diff against BASE (`.github/scripts/affected_targets.py`,
# which falls back to the full list on global or build-system changes). Run it
# before pushing to catch golden, ledger and parity failures without a CI round
# trip. Targets this machine can't build (Apple without Xcode, Android without
# ANDROID_HOME) are skipped, as in CI's Linux job.
#
#   tools/local_ci.sh                 # against origin/main
#   tools/local_ci.sh BASE [ARGS...]  # extra ARGS go to `bazel test`
set -euo pipefail

base="${1:-origin/main}"
shift $(( $# > 0 ? 1 : 0 ))
cd "$(git rev-parse --show-toplevel)"

# `make codegen` writes these gitignored accessors into the Flutter package, where the runtime
# size ratchet counts them; CI never has them.
if compgen -G "client/flutter/sdk/lib/src/ffi/upb_node*.g.dart" >/dev/null; then
  echo "note: client/flutter/sdk/lib/src/ffi/upb_node*.g.dart (from make codegen) make" \
    "//tools:runtime_size_ratchet_test fail locally; delete them to match CI." >&2
fi

targets="$(mktemp)"
trap 'rm -f "$targets"' EXIT
python3 .github/scripts/affected_targets.py \
  --base "$base" \
  --targets-file .github/bazel_targets.txt \
  --output "$targets"
if [ ! -s "$targets" ]; then
  echo "No affected Bazel test targets."
  exit 0
fi
bazel test --build_tests_only --skip_incompatible_explicit_targets --keep_going \
  --target_pattern_file="$targets" "$@"
