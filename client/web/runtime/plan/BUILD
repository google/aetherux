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

# An app's web runtime plan (which plugins its runtime bundles and which load
# lazily), resolved from its aether_app_config.json against
# client/web/runtime/plugins.json, and the builder that turns a plan into the
# app's runtime files.

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# For the source scans in //tools
# (run_web_runtime_test, oss_compliance_test).
filegroup(
    name = "plan_sources",
    srcs = ["BUILD"] + glob(["src/*.rs"]),
)

_MANIFEST = "//client/web/runtime:plugins.json"

rust_library(
    name = "aether_runtime_plan",
    srcs = [
        "src/build.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
    ],
    compile_data = [_MANIFEST],
    edition = "2021",
    rustc_env = {
        "AETHER_PLUGIN_MANIFEST_PATH": "$(execpath %s)" % _MANIFEST,
    },
    deps = [
        "//common:aether_common",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
        "@crate_index//:zopfli",
    ],
)

rust_test(
    name = "aether_runtime_plan_test",
    size = "small",
    compile_data = [
        _MANIFEST,
        "//apps/aether_a2ui:aether_app_config.json",
        "//apps/aetherux:aether_app_config.json",
        "//apps/templates/blank:aether_app_config.json",
    ],
    crate = ":aether_runtime_plan",
    edition = "2021",
    rustc_env = {
        "AETHER_PLUGIN_MANIFEST_PATH": "$(execpath %s)" % _MANIFEST,
        "AETHER_A2UI_APP_CONFIG": "$(execpath //apps/aether_a2ui:aether_app_config.json)",
        "AETHER_BLANK_APP_CONFIG": "$(execpath //apps/templates/blank:aether_app_config.json)",
        "AETHER_UX_APP_CONFIG": "$(execpath //apps/aetherux:aether_app_config.json)",
    },
)

rust_binary(
    name = "aether_runtime_builder",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [
        ":aether_runtime_plan",
        "@crate_index//:serde_json",
    ],
)

_ESBUILD = "//third_party/golang/esbuild/cmd/esbuild"

_RUNTIME_ENTRY = "//client/web/runtime:src/aether.ts"

# Builds pinned runtime configurations with esbuild and holds them to
# testdata/size_ledger.json: min.gz size (a ratchet), exact source modules,
# production stripping and precompression.
rust_test(
    name = "aether_runtime_build_test",
    size = "medium",
    srcs = ["src/build_tests.rs"],
    compile_data = [
        "testdata/size_ledger.json",
        "//apps/aetherux:aether_app_config.json",
        "//apps/templates/blank:aether_app_config.json",
        "//server/studio:aether_app_config.json",
    ],
    data = [
        _ESBUILD,
        _RUNTIME_ENTRY,
        "//client/web/runtime:runtime_sources",
    ],
    edition = "2021",
    rustc_env = {
        "AETHER_BLANK_APP_CONFIG": "$(execpath //apps/templates/blank:aether_app_config.json)",
        "AETHER_ESBUILD": "$(rootpath %s)" % _ESBUILD,
        "AETHER_RUNTIME_ENTRY": "$(rootpath %s)" % _RUNTIME_ENTRY,
        "AETHER_SIZE_LEDGER": "$(execpath testdata/size_ledger.json)",
        "AETHER_STUDIO_APP_CONFIG": "$(execpath //server/studio:aether_app_config.json)",
        "AETHER_UX_APP_CONFIG": "$(execpath //apps/aetherux:aether_app_config.json)",
    },
    deps = [
        ":aether_runtime_plan",
        "@crate_index//:flate2",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
    ],
)
