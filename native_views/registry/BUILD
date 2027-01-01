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

MANIFESTS = "//native_views:registry_manifests"

MODULES = "//native_views:registry_modules"

REGISTRY_ENV = {
    "AETHER_NATIVE_VIEW_MANIFESTS": "$(execpath " + MANIFESTS + ")",
    "AETHER_NATIVE_VIEW_MODULES": "$(execpath " + MODULES + ")",
}

# The first-party native view packages, embedded at build time from their
# manifests and modules. The one place compilers, SSR and the server learn which packages
# exist; none of them names a package.
rust_library(
    name = "aether_native_view_registry",
    srcs = ["lib.rs"],
    compile_data = [
        MANIFESTS,
        MODULES,
    ],
    edition = "2021",
    rustc_env = REGISTRY_ENV,
    deps = ["//deps/rust:serde_json"],
)

rust_test(
    name = "aether_native_view_registry_test",
    size = "small",
    compile_data = [
        MANIFESTS,
        MODULES,
    ],
    crate = ":aether_native_view_registry",
    edition = "2021",
    rustc_env = REGISTRY_ENV,
)

rust_test(
    name = "aot_registry_test",
    size = "small",
    srcs = ["aot_registry_test.rs"],
    edition = "2021",
    deps = [
        ":aether_native_view_registry",
        "//native_views:aether_native_view_aot_registry",
    ],
)
