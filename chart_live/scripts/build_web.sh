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

# Builds the compiler for the web and copies it into the npm package:
#   packages/mermaid-live/src/mermaid_live.wasm
# Pass `--svg-only` (or `MERMAID_LIVE_SVG_ONLY=1`) to omit the CL2D / AE2D
# binary scene encoders when the host only renders SVG.
# Runs `wasm-opt -Oz` too when it is on PATH (binaryen).
set -euo pipefail
cd "$(dirname "$0")/.."

extra_args=()
if [[ "${1:-}" == "--svg-only" || "${MERMAID_LIVE_SVG_ONLY:-0}" == "1" ]]; then
  extra_args+=(--features svg-only)
fi

cargo build --target wasm32-unknown-unknown --profile wasm -p mermaid-live-ffi "${extra_args[@]}"
target_dir="${CARGO_TARGET_DIR:-target}"
out=packages/mermaid-live/src/mermaid_live.wasm
cp "$target_dir/wasm32-unknown-unknown/wasm/mermaid_live_ffi.wasm" "$out"
if command -v wasm-opt >/dev/null; then
  # The features Rust's wasm32 target enables by default.
  wasm-opt -Oz --strip-debug --strip-producers \
    --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
    --enable-mutable-globals --enable-multivalue --enable-reference-types \
    "$out" -o "$out"
fi
raw=$(wc -c <"$out")
gz=$(gzip -9 -c "$out" | wc -c)
echo "$out: $raw bytes, $gz gzipped"
