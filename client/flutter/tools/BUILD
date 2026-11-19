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
load("@rules_python//python:defs.bzl", "py_library")
load("@rules_python//python:defs.bzl", "py_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "gen_dart_accessors.py",
    "stage_flutter.py",
])

filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "gen_dart_accessors.py",
        "gen_dart_accessors_test.py",
        "stage_flutter.py",
        "stage_flutter_test.py",
    ],
)

py_library(
    name = "gen_dart_accessors_lib",
    srcs = ["gen_dart_accessors.py"],
)

py_binary(
    name = "gen_dart_accessors",
    srcs = ["gen_dart_accessors.py"],
    data = [
        "//tools:gen_node_accessors.py",
    ],
    main = "gen_dart_accessors.py",
)

py_test(
    name = "gen_dart_accessors_test",
    srcs = ["gen_dart_accessors_test.py"],
    data = [
        "gen_dart_accessors.py",
        "//protocol:layout.proto",
        "//tools:gen_node_accessors.py",
    ],
    main = "gen_dart_accessors_test.py",
)

py_library(
    name = "stage_flutter_lib",
    srcs = ["stage_flutter.py"],
)

py_test(
    name = "stage_flutter_test",
    srcs = ["stage_flutter_test.py"],
    data = [
        "stage_flutter.py",
        "//client/flutter/harness:oss_sources",
        "//tools:agent_tools_codegen.py",
        "//tools:native_view_packages.py",
    ],
    main = "stage_flutter_test.py",
)
