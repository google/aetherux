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

# Times a game's frame (docs/game_benchmarks.md). Never a dependency of an app.

load("//build_defs:rust.bzl", "rust_binary")

licenses(["notice"])

package(default_applicable_licenses = ["//:license"])

# AETHER_SIM_LIB=libthree_live_sim.so bazel run -c opt //native_views/game/bench:frame_bench
rust_binary(
    name = "frame_bench",
    srcs = ["main.rs"],
    compile_data = [
        "busy_game.js",
        "//native_views:game/js/game_runtime.js",
    ],
    edition = "2021",
    deps = [
        "//client/core/ios:aether_client_core_shared",
        "//deps/rust:serde_json",
    ],
)
