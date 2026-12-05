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

# Canonical (deterministic) wire encoding for the Aether protocol messages.
#
# The Rust protobuf runtime serializes map entries in hash-table order, so
# equal messages need not produce equal bytes. `aether_wire` re-encodes wire
# bytes through upb's deterministic encoder (map entries sorted by key) so the
# compiled bytes -- and every hash derived from them: the layout fingerprint,
# bundle ids, cache keys -- are stable across processes and builds of one
# toolchain. See src/lib.rs for the contract.
#
# The shim needs the C mini tables generated for layout.proto and upb's C
# runtime (//deps/proto).

load("//build_defs:android.bzl", "kt_jvm_library")
load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:config.bzl", "project_path")
load("//build_defs:proto.bzl", "upb_c_proto_library", "upb_minitable_proto_library")
load("//build_defs:rust.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

genrule(
    name = "generate_upb_kotlin_proto",
    srcs = [
        "//protocol:google/api/expr/v1alpha1/syntax.proto",
        "//protocol:layout.proto",
    ],
    outs = [
        "UpbExprProto.kt",
        "UpbLayoutProto.kt",
    ],
    cmd = "$(execpath //tools:gen_upb_kotlin_proto) " +
          "--layout_proto $(execpath //protocol:layout.proto) " +
          "--expr_proto $(execpath //protocol:google/api/expr/v1alpha1/syntax.proto) " +
          "--layout_kt_out $(execpath UpbLayoutProto.kt) " +
          "--expr_kt_out $(execpath UpbExprProto.kt)",
    tools = ["//tools:gen_upb_kotlin_proto"],
)

kt_jvm_library(
    name = "upb_kotlin_proto",
    srcs = [":generate_upb_kotlin_proto"],
    constraints = ["android"],
)

upb_c_proto_library(
    name = "layout_upb_c_proto",
    deps = ["//protocol:layout_proto"],
)

upb_minitable_proto_library(
    name = "layout_upb_minitable",
    visibility = ["//visibility:private"],
    deps = ["//protocol:layout_proto"],
)

upb_minitable_proto_library(
    name = "repository_bundle_upb_minitable",
    visibility = ["//visibility:private"],
    deps = ["//protocol:repository_bundle_proto"],
)

# The C half: decode with the generated mini tables, re-encode
# deterministically. Only reachable through `aether_wire`.
cc_library(
    name = "canonical_c",
    srcs = ["canonical.c"],
    # Includes are from the project's root (`protocol/layout.upb_minitable.h`,
    # `deps/proto/upb_api.h`), wherever the project is in the workspace: in the
    # source tree for checked-in headers and in the output tree for generated
    # ones.
    copts = [
        "-I" + project_path(),
        "-I$(BINDIR)/" + project_path(),
    ],
    # Linked into the Rust crates, never loaded as a shared library.
    linkstatic = True,
    visibility = ["//visibility:private"],
    deps = [
        ":layout_upb_minitable",
        ":repository_bundle_upb_minitable",
        "//deps/proto:upb",
    ],
)

rust_library(
    name = "aether_wire",
    srcs = ["src/lib.rs"],
    edition = "2021",
    deps = [
        ":canonical_c",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
    ],
)

rust_test(
    name = "aether_wire_test",
    size = "small",
    crate = ":aether_wire",
    edition = "2021",
)
