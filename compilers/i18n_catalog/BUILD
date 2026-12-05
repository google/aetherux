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

load("//build_defs:rust.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "i18n_catalog_sources",
    srcs = [
        "src/android_strings.rs",
        "src/catalog.rs",
        "src/lib.rs",
        "src/parser.rs",
        "src/pseudo.rs",
        "tests/fuzz_test.rs",
    ],
)

rust_library(
    name = "aether_i18n_catalog",
    srcs = [
        "src/android_strings.rs",
        "src/catalog.rs",
        "src/lib.rs",
        "src/parser.rs",
        "src/pseudo.rs",
    ],
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//deps/rust:icu_locale",
        "//deps/rust:icu_plurals",
        "//deps/rust:roxmltree",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_i18n_catalog_test",
    size = "small",
    crate = ":aether_i18n_catalog",
    edition = "2021",
)

rust_test(
    name = "aether_i18n_catalog_fuzz_test",
    size = "small",
    srcs = ["tests/fuzz_test.rs"],
    edition = "2021",
    deps = [
        ":aether_i18n_catalog",
        "//common:aether_common",
        "//deps/rust:serde_json",
    ],
)

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob(["src/**/*.rs"]),
)
