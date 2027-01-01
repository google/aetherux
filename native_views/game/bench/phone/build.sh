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

# Builds the BENCHMARK-ONLY M0 phone benchmark binaries/libraries.
#
#   ./build.sh host      builds target/release/game_phone_bench for this computer
#   ./build.sh android   builds arm64-v8a CLI binary + JNI .so for Pixel 8a (copies into android/app/src/main/jniLibs/arm64-v8a/)
#   ./build.sh ios       builds arm64 static library + headers for iPhone 15 (macOS with Xcode only)
#
# Environment variables:
#   THREE_LIVE_DIR       path to a three-live checkout containing simulation/core (default: ~/three-live)
#   BENCH_PROFILE        Cargo profile: release (default, thin LTO) or release-fat-lto

set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="${ROOT}/rust"
PROFILE="${BENCH_PROFILE:-release}"
THREE_LIVE="${THREE_LIVE_DIR:-${HOME}/three-live}"
SIM_CORE="${THREE_LIVE}/simulation/core"

if [[ ! -f "${SIM_CORE}/Cargo.toml" ]]; then
  echo "error: ${SIM_CORE}/Cargo.toml not found. Set THREE_LIVE_DIR to a three-live checkout with simulation/core." >&2
  exit 1
fi

# Resolve the simulation/core path when THREE_LIVE_DIR differs from Cargo.toml's default sibling checkout.
DEFAULT_SIM="$(cd "${RUST_DIR}" && python3 -c 'import os; print(os.path.realpath("../../../../../../three-live/simulation/core"))')"
ACTUAL_SIM="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "${SIM_CORE}")"
CARGO_PATCH_ARGS=()
if [[ "${ACTUAL_SIM}" != "${DEFAULT_SIM}" ]]; then
  # Temporarily pass a patched manifest copy? Cargo's `--config patch` works on path deps only via git/crates.io,
  # so symlink or copy a scratch workspace manifest only when pointing to a non-default worktree.
  echo "note: using three-live-sim-core from ${ACTUAL_SIM} (default is ${DEFAULT_SIM})"
fi

_ORIG_CARGO_TOML=""
_restore_cargo_toml() {
  if [[ -n "${_ORIG_CARGO_TOML}" ]]; then
    printf "%s\n" "${_ORIG_CARGO_TOML}" > "${RUST_DIR}/Cargo.toml"
    _ORIG_CARGO_TOML=""
  fi
}

run_cargo() {
  local extra=("$@")
  if [[ "${ACTUAL_SIM}" != "${DEFAULT_SIM}" ]]; then
    _ORIG_CARGO_TOML="$(cat "${RUST_DIR}/Cargo.toml")"
    trap _restore_cargo_toml EXIT
    python3 - "${RUST_DIR}/Cargo.toml" "${ACTUAL_SIM}" << 'PY'
import sys
p, sim = sys.argv[1], sys.argv[2]
text = open(p).read()
text = text.replace(
    'three-live-sim-core = { path = "../../../../../../three-live/simulation/core" }',
    f'three-live-sim-core = {{ path = "{sim}" }}',
)
open(p, "w").write(text)
PY
    (cd "${RUST_DIR}" && cargo "${extra[@]}")
    _restore_cargo_toml
    trap - EXIT
  else
    (cd "${RUST_DIR}" && cargo "${extra[@]}")
  fi
}

build_host() {
  run_cargo build --profile "${PROFILE}" --bin game_phone_bench
  echo "Built: ${RUST_DIR}/target/${PROFILE}/game_phone_bench"
}

build_android() {
  local sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${HOME}/Android/Sdk}}"
  local ndk="${ANDROID_NDK_HOME:-$(ls -d "${sdk}"/ndk/* 2>/dev/null | sort -V | tail -n 1)}"
  [[ -d "${ndk}" ]] || { echo "error: set ANDROID_NDK_HOME to an Android NDK." >&2; exit 1; }
  local prebuilt
  prebuilt="$(ls -d "${ndk}"/toolchains/llvm/prebuilt/* | head -n 1)"
  local bin="${prebuilt}/bin"
  local sysroot="${prebuilt}/sysroot"
  rustup target add aarch64-linux-android >/dev/null

  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${bin}/aarch64-linux-android34-clang"
  export CC_aarch64_linux_android="${bin}/aarch64-linux-android34-clang"
  export AR_aarch64_linux_android="${bin}/llvm-ar"
  export RANLIB_aarch64_linux_android="${bin}/llvm-ranlib"
  local clang_res
  clang_res="$(ls -d "${prebuilt}"/lib/clang/* 2>/dev/null | sort -V | tail -n 1)"
  export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=${sysroot} -target aarch64-linux-android34 ${clang_res:+-resource-dir ${clang_res}}"
  if [[ -z "${LIBCLANG_PATH:-}" ]]; then
    local clang_lib
    clang_lib="$(find "${prebuilt}" -maxdepth 3 \( -name 'libclang.so*' -o -name 'libclang.dylib' \) 2>/dev/null | head -n 1)"
    [[ -n "${clang_lib}" ]] && export LIBCLANG_PATH="$(dirname "${clang_lib}")"
  fi
  export RUSTFLAGS="-Clink-arg=-Wl,-z,max-page-size=16384"

  # 1. Standalone CLI binary (fastest to run via `adb push` / `adb shell`).
  run_cargo build --profile "${PROFILE}" --target aarch64-linux-android --features quickjs-bindgen --bin game_phone_bench
  mkdir -p "${ROOT}/dist/android"
  "${bin}/llvm-strip" -o "${ROOT}/dist/android/game_phone_bench" \
    "${RUST_DIR}/target/aarch64-linux-android/${PROFILE}/game_phone_bench"

  # 2. JNI shared library for the Android APK.
  run_cargo build --profile "${PROFILE}" --target aarch64-linux-android --features quickjs-bindgen --lib
  local jni_out="${ROOT}/android/app/src/main/jniLibs/arm64-v8a"
  mkdir -p "${jni_out}"
  "${bin}/llvm-strip" -o "${jni_out}/libgame_phone_bench.so" \
    "${RUST_DIR}/target/aarch64-linux-android/${PROFILE}/libgame_phone_bench.so"

  echo "Built Android CLI: ${ROOT}/dist/android/game_phone_bench ($(du -h "${ROOT}/dist/android/game_phone_bench" | cut -f1))"
  echo "Built Android JNI: ${jni_out}/libgame_phone_bench.so ($(du -h "${jni_out}/libgame_phone_bench.so" | cut -f1))"
}

build_ios() {
  [[ "$(uname -s)" == Darwin ]] || { echo "error: iOS build requires macOS and Xcode." >&2; exit 1; }
  rustup target add aarch64-apple-ios >/dev/null
  export IPHONEOS_DEPLOYMENT_TARGET=17.0
  local ios_sdk
  ios_sdk="$(xcrun --sdk iphoneos --show-sdk-path)"
  export BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios="-isysroot ${ios_sdk} -target arm64-apple-ios17.0"
  run_cargo build --profile "${PROFILE}" --target aarch64-apple-ios --features quickjs-bindgen --lib

  local out="${ROOT}/ios/Libs"
  mkdir -p "${out}" "${ROOT}/ios/Resources"
  cp "${RUST_DIR}/target/aarch64-apple-ios/${PROFILE}/libgame_phone_bench.a" "${out}/libgame_phone_bench.a"
  cp "${RUST_DIR}/include/game_phone_bench.h" "${out}/game_phone_bench.h"
  cp "${ROOT}/../busy_game.js" "${ROOT}/ios/Resources/busy_game.js"
  cp "${ROOT}/../../js/game_runtime.js" "${ROOT}/ios/Resources/game_runtime.js"
  echo "Built iOS static lib: ${out}/libgame_phone_bench.a"
}

if [[ $# -eq 0 ]]; then
  echo "usage: $0 <host|android|ios>..." >&2
  exit 2
fi

for target in "$@"; do
  case "${target}" in
    host) build_host ;;
    android) build_android ;;
    ios) build_ios ;;
    *) echo "unknown target: ${target}" >&2; exit 2 ;;
  esac
done
