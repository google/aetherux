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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

rust_binary(
    name = "seed_d2c_mocks",
    srcs = ["tools/seed_d2c_mocks.rs"],
    data = ["//core:hermetic_test_fonts"],
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "//tools:aether_mock_inspect",
        "//tools:aether_render_lib",
    ],
)

rust_test(
    name = "seed_d2c_mocks_test",
    size = "medium",
    crate = ":seed_d2c_mocks",
    data = ["//core:hermetic_test_fonts"],
)

rust_binary(
    name = "seed_tutorial_evals",
    srcs = ["tools/seed_tutorial_evals.rs"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
    ],
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "//tools:aether_mock_inspect",
        "//tools:aether_render_lib",
        "//third_party/protobuf/rust:protobuf",
        "@crate_index//:serde",
        "@crate_index//:serde_json",
    ],
)

rust_test(
    name = "seed_tutorial_evals_test",
    size = "medium",
    crate = ":seed_tutorial_evals",
    data = [
        "//apps/aetherux:corpus_sources",
        "//core:hermetic_test_fonts",
        "//native_views:manifests",
    ],
)

filegroup(
    name = "oss_sources",
    srcs = glob(
        [
            "**/*.dart",
            "**/*.json",
            "**/*.kt",
            "**/*.md",
            "**/*.png",
            "**/*.rs",
            "**/*.swift",
            "**/*.ts",
            "**/*.tsx",
            "**/*.txt",
            "BUILD",
        ],
        exclude = [
            "node_modules/**",
            "results/**",
        ],
    ),
)
