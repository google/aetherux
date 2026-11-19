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

"""Where `@aether/three-live` finds the ThreeLive engine (README.md).

The engine is a separate project. This file is the only place in Aether that
names its Bazel repository, so moving the engine is a change to
`THREE_LIVE_ROOT` alone. Open-source builds point it at the `@three_live`
module.
"""

# The engine's Bazel package root.
THREE_LIVE_ROOT = "@three_live/"

# Swift module names follow the declaring package (rules_swift), so the iOS
# engine modules are aliased by their derived names.
THREE_LIVE_IOS_MODULE_PREFIX = "three_live"

# Android runtime (pure Kotlin, zero JNI, zero Boa) and Boa-free C-ABI kernels.
THREE_LIVE_ANDROID_RUNTIME = THREE_LIVE_ROOT + "/mobile:threelive_android_runtime"
THREE_LIVE_ANDROID_KERNELS = THREE_LIVE_ROOT + "/mobile:threelive_android_kernels"
THREE_LIVE_KERNELS_LIB = THREE_LIVE_ROOT + "/compiler:three_live_kernels"
THREE_LIVE_KERNELS_SHARED = THREE_LIVE_ROOT + "/compiler:three_live_kernels_shared"

# iOS runtime (Swift, zero Boa) and Boa-free C-ABI kernels, with module aliases.
THREE_LIVE_IOS_RUNTIME = THREE_LIVE_ROOT + "/mobile:ThreeLiveRuntime"
THREE_LIVE_IOS_RUNTIME_MODULE = THREE_LIVE_IOS_MODULE_PREFIX + "_mobile_ThreeLiveRuntime"
THREE_LIVE_IOS_KERNELS = THREE_LIVE_ROOT + "/mobile:ThreeLiveKernels"
THREE_LIVE_IOS_KERNELS_MODULE = THREE_LIVE_IOS_MODULE_PREFIX + "_mobile_ThreeLiveKernels"
THREE_LIVE_IOS_KERNELS_C_MODULE = THREE_LIVE_IOS_MODULE_PREFIX + "_mobile_ThreeLiveKernelsC"

# Hosted compiler bundle (`ThreeEngine` IIFE) and engine requirements manifest,
# evaluated inside Aether's single Boa runtime (`script_modules.rs`).
THREE_LIVE_COMPILER_BUNDLE = THREE_LIVE_ROOT + "/three-live:compile_three_author_engine"
THREE_LIVE_ENGINE_REQUIREMENTS = THREE_LIVE_ROOT + "/three-live:engine-requirements.json"

# Standalone native compiler targets used ONLY by parity tests and `tools/script_bench`
# (never linked by `@aether/three-live` or Aether client binaries).
THREE_LIVE_COMPILER_LIB = THREE_LIVE_ROOT + "/compiler:three_live_compiler"
THREE_LIVE_AUTHOR_ENGINE_ASSET = THREE_LIVE_ROOT + "/three-live:three_author_engine_asset"

# Web bundles, staged as the package's `web.vendor` files.
THREE_LIVE_WEB = THREE_LIVE_ROOT + "/three-live:compile_three_live_full_min"
XR_LIVE_WEB = THREE_LIVE_ROOT + "/xr-live:compile_xr_live_full_min"
