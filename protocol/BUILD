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

load("//build_defs:apple.bzl", "swift_library", "swift_module_reexports", "swift_proto_library")
load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:proto.bzl", "cc_proto_library", "proto_library", "rust_upb_proto_alias", "rust_upb_proto_library", "rust_upb_proto_runtime")
load("//build_defs:python.bzl", "py_binary", "py_proto_library")
load("//build_defs:rust.bzl", "rust_library", "rust_test")

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

licenses(["notice"])

proto_library(
    name = "layout_proto",
    srcs = ["layout.proto"],
    deps = [
        "//deps/proto:expr_proto",
    ],
)

# Default gRPC contract for grpc-configured server actions. Developers generate
# server stubs from this in their own backend; clients hand-encode `FormData` /
# decode `ActionResponse` from `layout.proto`, so no codegen targets here yet.
proto_library(
    name = "action_service_proto",
    srcs = ["action_service.proto"],
    has_services = True,
    deps = [":layout_proto"],
)

cc_proto_library(
    name = "layout_cc_proto",
    deps = [":layout_proto"],
)

swift_proto_library(
    name = "layout_swift_proto",
    deps = [":layout_proto"],
)

swift_proto_library(
    name = "expr_swift_proto",
    deps = ["//deps/proto:expr_proto"],
)

# The Swift protos' module names are the build's own (after the proto_library labels), so sources
# import them through `AetherProtocol`, which re-exports them.
swift_module_reexports(
    name = "aether_protocol_export_swift",
    out = "AetherProtocolExport.swift",
    deps = [
        ":expr_swift_proto",
        ":layout_swift_proto",
    ],
)

swift_library(
    name = "AetherProtocol",
    srcs = [":aether_protocol_export_swift"],
    module_name = "AetherProtocol",
    deps = [
        ":expr_swift_proto",
        ":layout_swift_proto",
    ],
)

proto_library(
    name = "repository_bundle_proto",
    srcs = ["repository_bundle.proto"],
    deps = [
        ":layout_proto",
        "//deps/proto:expr_proto",
    ],
)

cc_proto_library(
    name = "repository_bundle_cc_proto",
    deps = [":repository_bundle_proto"],
)

# The protobuf Rust runtime (upb kernel) as the crate `protobuf`, and the Rust
# protos built on it.
rust_upb_proto_runtime(name = "protobuf")

rust_upb_proto_alias(
    name = "expr_rust_proto",
    actual = "//deps/proto:expr_rust_proto",
)

rust_upb_proto_library(
    name = "layout_rust_proto",
    deps = [":layout_proto"],
)

rust_upb_proto_library(
    name = "repository_bundle_rust_proto",
    deps = [":repository_bundle_proto"],
)

py_proto_library(
    name = "layout_py_pb2",
    deps = [":layout_proto"],
)

py_binary(
    name = "compile_test_dashboard",
    srcs = ["compile_test_dashboard.py"],
    deps = [":layout_py_pb2"],
)

py_binary(
    name = "generate_dictionary",
    srcs = ["generate_dictionary.py"],
    data = [
        "dictionary/aether_v1.dict",
    ],
    type_checking = True,
)

py_proto_library(
    name = "repository_bundle_py_pb2",
    deps = [":repository_bundle_proto"],
)

cc_library(
    name = "aether_headers",
    hdrs = glob([
        "include/aether/**/*.h",
        "include/aether/**/*.hpp",
    ]),
    includes = ["include"],
)

rust_library(
    name = "aether_protocol",
    srcs = glob(["src/**/*.rs"]),
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["--cap-lints=allow"],
)

rust_library(
    name = "aether_literal_json",
    srcs = ["literal_json/lib.rs"],
    crate_root = "literal_json/lib.rs",
    edition = "2021",
    deps = [
        ":layout_rust_proto",
        ":protobuf",
        "//common:aether_common",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_literal_json_test",
    size = "small",
    crate = ":aether_literal_json",
    edition = "2021",
)

rust_library(
    name = "aether_lfh",
    srcs = ["lfh/lib.rs"],
    crate_root = "lfh/lib.rs",
    edition = "2021",
    deps = [
        ":layout_rust_proto",
        ":protobuf",
        "//common:aether_common",
        "//protocol/wire:aether_wire",
    ],
)

rust_test(
    name = "aether_lfh_test",
    size = "small",
    crate = ":aether_lfh",
    edition = "2021",
)

rust_test(
    name = "aether_protocol_test",
    size = "small",
    crate = ":aether_protocol",
    edition = "2021",
)

filegroup(
    name = "dictionary_files",
    srcs = glob(["dictionary/**/*"]),
)

# `layout.proto` is consumed directly as a source file by the node-accessor and
# build-version genrules in core/, client/web/ssr, client/android/compose and
# client/ios/swiftui. A package's `default_visibility` does not cover source
# files, so those genrules need it exported explicitly.
exports_files([
    "BUILD",
    "dictionary/aether_v1.dict",
    "google/api/expr/v1alpha1/syntax.proto",
    "include/aether/aether_c_bridge.h",
    "layout.proto",
])
