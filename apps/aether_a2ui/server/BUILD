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

# Interactive A2UI Restaurant Finder backend embedding `aether_server_lib`.

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

rust_binary(
    name = "server",
    srcs = ["main.rs"],
    compile_data = [
        "//apps/aether_a2ui:app_sources",
    ],
    data = [
        "//apps/aether_a2ui:app_sources",
        "//apps/aether_a2ui:dist",
    ],
    edition = "2021",
    env = {
        "A2UI_APP_ROOT": "apps/aether_a2ui",
    },
    deps = [
        "//common:aether_common",
        "//compilers/a2ui:aether_a2ui_compiler",
        "//server:aether_server_lib",
        "@crate_index//:axum",
        "@crate_index//:serde_json",
        "@crate_index//:tokio",
    ],
)

rust_test(
    name = "server_test",
    size = "medium",
    srcs = ["main.rs"],
    compile_data = [
        "//apps/aether_a2ui:app_sources",
    ],
    data = [
        "//apps/aether_a2ui:app_sources",
        "//apps/aether_a2ui:dist",
        "//core:hermetic_test_fonts",
    ],
    edition = "2021",
    env = {
        "A2UI_APP_ROOT": "apps/aether_a2ui",
    },
    deps = [
        "//common:aether_common",
        "//compilers/a2ui:aether_a2ui_compiler",
        "//server:aether_server_lib",
        "@crate_index//:axum",
        "@crate_index//:serde_json",
        "@crate_index//:tokio",
        "@crate_index//:tower",
    ],
)
