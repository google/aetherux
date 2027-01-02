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

The engine is a separate project, which deps/three_live.bzl locates (the
open-source build names its Bazel module).
"""

load("//build_defs:config.bzl", "OPEN_SOURCE")
load(
    "//deps:three_live.bzl",
    _THREE_LIVE_IOS_KERNELS_C_MODULE = "THREE_LIVE_IOS_KERNELS_C_MODULE",
    _THREE_LIVE_IOS_KERNELS_MODULE = "THREE_LIVE_IOS_KERNELS_MODULE",
    _THREE_LIVE_IOS_RUNTIME_MODULE = "THREE_LIVE_IOS_RUNTIME_MODULE",
    _THREE_LIVE_ROOT = "THREE_LIVE_ROOT",
)

# The engine's Bazel package root.
THREE_LIVE_ROOT = _THREE_LIVE_ROOT

# Android runtime (pure Kotlin, zero JNI, zero Boa) and Boa-free C-ABI kernels.
THREE_LIVE_ANDROID_RUNTIME = THREE_LIVE_ROOT + "/mobile:threelive_android_runtime"
THREE_LIVE_ANDROID_KERNELS = THREE_LIVE_ROOT + "/mobile:threelive_android_kernels"
THREE_LIVE_KERNELS_LIB = THREE_LIVE_ROOT + "/compiler:three_live_kernels"
THREE_LIVE_KERNELS_SHARED = THREE_LIVE_ROOT + "/compiler:three_live_kernels_shared"

# iOS runtime (Swift, zero Boa) and Boa-free C-ABI kernels. Their Swift module
# names are the engine build's own, so sources import them through aliases.
THREE_LIVE_IOS_RUNTIME = THREE_LIVE_ROOT + "/mobile:ThreeLiveRuntime"
THREE_LIVE_IOS_RUNTIME_MODULE = _THREE_LIVE_IOS_RUNTIME_MODULE
THREE_LIVE_IOS_KERNELS = THREE_LIVE_ROOT + "/mobile:ThreeLiveKernels"
THREE_LIVE_IOS_KERNELS_MODULE = _THREE_LIVE_IOS_KERNELS_MODULE
THREE_LIVE_IOS_KERNELS_C_MODULE = _THREE_LIVE_IOS_KERNELS_C_MODULE

# Hosted compiler bundle (`ThreeEngine` IIFE), all-in-one domain kits bundle
# (v2.0 decoupled kits from `compiler-bundle`), and engine requirements manifest,
# evaluated inside Aether's single Boa runtime (`script_modules.rs`).
THREE_LIVE_COMPILER_BUNDLE = THREE_LIVE_ROOT + "/three-live:compile_three_author_engine"
THREE_LIVE_KITS_BUNDLE = THREE_LIVE_ROOT + "/three-live:compile_three_live_kits_min"
THREE_LIVE_ENGINE_REQUIREMENTS = THREE_LIVE_ROOT + "/three-live:engine-requirements.json"

# Standalone native compiler targets used ONLY by parity tests and `three-live/bench`
# (never linked by `@aether/three-live` or Aether client binaries).
THREE_LIVE_COMPILER_LIB = THREE_LIVE_ROOT + "/compiler:three_live_compiler"
THREE_LIVE_AUTHOR_ENGINE_ASSET = THREE_LIVE_ROOT + "/three-live:three_author_engine_asset"

# Primary web bundle, staged as `three-live-full.js`.
THREE_LIVE_WEB = THREE_LIVE_ROOT + "/three-live:compile_three_live_full_min"

# Opt-in runtime, XR, spatial, simulation, and editing plugin bundles loaded on
# demand next to `three-live-full.js` (v2.0 folded `xr-live` into these plugins).
THREE_LIVE_WEB_PLUGINS = {
    "three-live-ai.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_ai_min",
    "three-live-edits.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_edits_min",
    "three-live-layers.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_layers_min",
    "three-live-lighting.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_lighting_min",
    "three-live-meshopt.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_meshopt_min",
    "three-live-mirrors.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_mirrors_min",
    "three-live-procedural.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_procedural_min",
    "three-live-robotics.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_robotics_min",
    "three-live-sim.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_sim_min",
    "three-live-spatial.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_spatial_min",
    "three-live-splat-webgpu.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_splat_webgpu_min",
    "three-live-walkthrough.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_walkthrough_min",
    "three-live-xr.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_xr_min",
    "three-live-xr-sensors.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_xr_sensors_min",
} | ({
    # The monorepo's three.js is too old to build it. Without it, the view uses WebGL.
    "three-live-full-webgpu.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_full_webgpu_min",
} if OPEN_SOURCE else {})

# A-la-carte domain kit bundles for the web `kits` prop. The script sandbox
# loads them from next to the engine bundle (`three-live-kit-<name>.min.js`,
# `three-live-kits.min.js`), so they are staged under these names.
THREE_LIVE_WEB_KITS = {
    "three-live-kit-architecture.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_architecture_min",
    "three-live-kit-furniture.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_furniture_min",
    "three-live-kit-industrial.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_industrial_min",
    "three-live-kit-interior.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_interior_min",
    "three-live-kit-landscape.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_landscape_min",
    "three-live-kit-mechanical.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_mechanical_min",
    "three-live-kit-science.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kit_science_min",
    "three-live-kits.min.js": THREE_LIVE_ROOT + "/three-live:compile_three_live_kits_min",
}
