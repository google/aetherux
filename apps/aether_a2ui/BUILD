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

# A2UI on Aether: static A2UI v1.0 surfaces served as Aether routes. See
# README.md.

load("//:defs.bzl", "aether_app_dist")
load("@rules_rust//rust:defs.bzl", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["aether_app_config.json"])

# The app the Aether server serves (`AETHER_ROOT` = this directory).
filegroup(
    name = "app_sources",
    srcs = [
        "aether_app_config.json",
    ] + glob([
        "src/**/*",
    ]),
)

# The built app: every route in `src/` (including the `.a2ui.json(l)`
# surfaces) precompiled to `dist/<route>.pb`, plus the web runtime, styles
# and tokens.
aether_app_dist(
    name = "dist",
    srcs = glob(["src/**/*"]),
    config = "aether_app_config.json",
    data = [
        "aether_app_config.json",
        "client_versions.json",
        "//core:styles",
        "//protocol:dictionary_files",
    ],
    entry_src = "src/index.tsx",
    out_dir_name = "dist",
)

# Every surface in `src/` compiles without errors or warnings.
rust_test(
    name = "surfaces_test",
    size = "small",
    srcs = ["tests/surfaces_test.rs"],
    data = glob(["src/**/*.a2ui.json*"]),
    edition = "2021",
    env = {"A2UI_APP_SRC": "apps/aether_a2ui/src"},
    deps = [
        "//common:aether_common",
        "//compilers/a2ui:aether_a2ui_compiler",
    ],
)
