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

load("@rules_python//python:defs.bzl", "py_binary")
load("//third_party/bazel_rules/rules_cc/cc:cc_library.bzl", "cc_library")
load("@rules_python//python:proto.bzl", "py_proto_library")
load("@rules_python//python:defs.bzl", "py_binary")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//third_party/protobuf/bazel:cc_proto_library.bzl", "cc_proto_library")
load("//third_party/protobuf/bazel:proto_library.bzl", "proto_library")
load("//tools/build_defs/swift:swift_library.bzl", "swift_library")
load("//tools/build_defs/swift:swift_proto_library.bzl", "swift_proto_library")
load("@protobuf//rust:defs.bzl", "rust_proto_library")

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

licenses(["notice"])

proto_library(
    name = "layout_proto",
    srcs = ["layout.proto"],
    deps = [
        "//google/api/expr/v1alpha1:expr",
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
    deps = ["//google/api/expr/v1alpha1:expr"],
)

genrule(
    name = "aether_protocol_export_swift",
    outs = ["AetherProtocolExport.swift"],
    cmd = "echo '@_exported import experimental_users_binghamj_aether_ux_protocol_layout_proto' > $@ && echo '@_exported import google_api_expr_v1alpha1_expr' >> $@",
)

swift_library(
    name = "AetherProtocol",
    srcs = [":aether_protocol_export_swift"],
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
        "//google/api/expr/v1alpha1:expr",
    ],
)

cc_proto_library(
    name = "repository_bundle_cc_proto",
    deps = [":repository_bundle_proto"],
)

rust_proto_library(
    name = "layout_rust_proto",
    deps = [":layout_proto"],
)

rust_proto_library(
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
        "@crate_index//:serde_json",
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
