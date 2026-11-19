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

# Builds the Android library: libmermaid_live_ffi.so for each ABI (cargo-ndk), then the AARs
# (Gradle 8; --no-gradle stops after the libraries). Needs the Android NDK (ANDROID_NDK_HOME),
# `cargo install cargo-ndk` and the Rust targets aarch64-linux-android, armv7-linux-androideabi
# and x86_64-linux-android.
set -euo pipefail
cd "$(dirname "$0")/.."

jni=mobile/android/core/src/main/jniLibs
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o "$jni" \
  build --release -p mermaid-live-ffi --features jni
for abi in arm64-v8a armeabi-v7a x86_64; do
  # cargo names the cdylib after the crate; Kotlin loads "mermaid_live_ffi".
  echo "$abi: $(wc -c <"$jni/$abi/libmermaid_live_ffi.so") bytes"
done
if [[ "${1:-}" != "--no-gradle" ]]; then
  gradle :mermaid-live-android:assembleRelease :mermaid-live-compose:assembleRelease
  ls -l mobile/android/*/build/outputs/aar/*.aar
fi
