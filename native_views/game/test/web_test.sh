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

# Builds the sample game for the web with the published packages, as a developer would, serves it
# with the page security that apps get, and plays it in Chrome (web_play.mjs).
#
# Needs: bazel build //server:aether_server //tools:aether_bundler //tools:aether_render \
#   //compilers/jsx:aether_compiler_cli
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
app="$(mktemp -d)/gem_collector"
cp -r "${root}/samples/gem_collector" "${app}"
cd "${app}"
npm install --no-audit --no-fund --no-save three-live@2.3.1 three-live-simulation@2.3.1
# Aether's own npm package brings esbuild; a checkout needs it from somewhere.
npm install --no-audit --no-fund --no-save --prefix "$(dirname "${app}")/tools" esbuild@0.28.2
PATH="$(dirname "${app}")/tools/node_modules/.bin:${PATH}"

export AETHER_TOOL="${root}/bazel-bin/tools/aether_render"
export AETHER_COMPILER="${root}/bazel-bin/compilers/jsx/aether_compiler_cli"
export AETHER_RUNTIME_SRC="${root}/client/web/runtime/src"
AETHER_ROOT="${root}" "${root}/bin/aether" build --platform=web

steps='[{"toward": "gem", "jump": true, "ticks": 600}]'
GYM_HASH="$("${root}/bin/aether" gym play --level first --steps "${steps}" |
  python3 -c 'import json, sys; print(json.load(sys.stdin)["hash"])')"
export GYM_HASH

AETHER_DIST_DIR="${root}/bazel-bin/dist" "${root}/bazel-bin/server/aether_server" > server.log 2>&1 &
server=$!
trap 'kill -9 "${server}" 2>/dev/null || true' EXIT
for _ in $(seq 30); do
  curl -sf -o /dev/null http://localhost:8080/index && break
  sleep 1
done
timeout 180 node "${root}/native_views/game/test/web_play.mjs" http://localhost:8080/index || {
  grep -i 'security\|error' server.log || true
  exit 1
}
