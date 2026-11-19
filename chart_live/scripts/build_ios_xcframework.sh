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

# Builds MermaidLiveFFI.xcframework (device, simulator and macOS slices of the C ABI) on macOS.
# Needs Xcode and the Rust targets aarch64-apple-ios, aarch64-apple-ios-sim, x86_64-apple-ios,
# aarch64-apple-darwin and x86_64-apple-darwin.
set -euo pipefail
cd "$(dirname "$0")/.."

out=target/xcframework
rm -rf "$out" && mkdir -p "$out/headers"
cp crates/mermaid-ffi/include/mermaid_live.h "$out/headers/"
cat >"$out/headers/module.modulemap" <<'MAP'
module MermaidLiveC {
    header "mermaid_live.h"
    export *
}
MAP

build() { cargo build --release -p mermaid-live-ffi --target "$1"; }
for t in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios aarch64-apple-darwin x86_64-apple-darwin; do
  build "$t"
done
lib=libmermaid_live_ffi.a
lipo -create target/aarch64-apple-ios-sim/release/$lib target/x86_64-apple-ios/release/$lib \
  -output "$out/sim-$lib"
lipo -create target/aarch64-apple-darwin/release/$lib target/x86_64-apple-darwin/release/$lib \
  -output "$out/macos-$lib"
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/$lib -headers "$out/headers" \
  -library "$out/sim-$lib" -headers "$out/headers" \
  -library "$out/macos-$lib" -headers "$out/headers" \
  -output "$out/MermaidLiveFFI.xcframework"
(cd "$out" && zip -qr MermaidLiveFFI.xcframework.zip MermaidLiveFFI.xcframework)
echo "$out/MermaidLiveFFI.xcframework.zip"
swift package compute-checksum "$out/MermaidLiveFFI.xcframework.zip"
