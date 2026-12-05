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

"""Where the Three-Live engine is (native_views/three-live/engine.bzl).

The engine is a separate project (github.com/google/three-live), the Bazel
module `three_live`. bazel/downloads.bzl builds it from its published
packages (npm, crates.io, JitPack, and GitHub release archives) until it builds
with Bazel itself.
"""

# The engine's Bazel package root.
THREE_LIVE_ROOT = "@three_live/"

# The Swift module names of the engine's iOS libraries.
THREE_LIVE_IOS_RUNTIME_MODULE = "three_live_mobile_ThreeLiveRuntime"
THREE_LIVE_IOS_KERNELS_MODULE = "three_live_mobile_ThreeLiveKernels"
THREE_LIVE_IOS_KERNELS_C_MODULE = "three_live_mobile_ThreeLiveKernelsC"

# Who may use the engine benchmarks (native_views/three-live/bench).
THREE_LIVE_BENCH_VISIBILITY = ["//visibility:public"]
