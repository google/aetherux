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

# Build-time Aether tooling callable from Swift tests and benchmarks (the iOS twin of
# `client/android/devtools`). Never a dependency of an app: it carries the style linker, which the
# shipped core does not.

load("//build_defs:apple.bzl", "swift_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:rust.bzl", "rust_library", "rust_test")
load("//build_defs:uniffi.bzl", "uniffi_swift_bindings")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

genrule(
    name = "uniffi_manifest_stub",
    outs = ["uniffi_manifest/Cargo.toml"],
    cmd = "printf '[package]\\nname = \"aether_devtools\"\\nversion = \"0.1.0\"\\n' > $@",
)

rust_library(
    name = "aether_devtools",
    testonly = True,
    srcs = ["src/lib.rs"],
    compile_data = [":uniffi_manifest_stub"],
    edition = "2021",
    rustc_env = {
        "CARGO_MANIFEST_DIR": "$(GENDIR)/" + project_path("client/ios/devtools/uniffi_manifest"),
    },
    deps = [
        "//compilers/styles:aether_styles",
        "//deps/rust:uniffi",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether_devtools_test",
    size = "small",
    crate = ":aether_devtools",
)

uniffi_swift_bindings(
    name = "aether_devtools_swift_bindings",
    testonly = True,
    lib_name = "aether_devtools",
    library = ":aether_devtools",
    module_name = "aether_devtoolsFFI",
)

# `aetherDevLink(screen:)` / `aetherDevStyleTableBytes()`. Test code wraps them (see
# `client/ios/swiftui/test/TestLinker.swift`) to also load the table into the client.
swift_library(
    name = "aether_devtools_swift_lib",
    testonly = True,
    srcs = [":aether_devtools_swift_bindings"],
    features = [
        "-swift.layering_check",
    ],
    module_name = "aether_devtools",
    deps = [
        ":aether_devtools",
        "//deps/apple:Foundation",
        "//deps/apple:_Builtin_stdbool",
        "//deps/apple:_Builtin_stddef",
        "//deps/apple:_Builtin_stdint",
        "//deps/apple:swift_foundation",
    ],
)
