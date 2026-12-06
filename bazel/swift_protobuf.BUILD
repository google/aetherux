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

# SwiftProtobuf, built as its SwiftPM package builds it: one Swift package
# (`package` access), Swift 6, ExistentialAny, and the default traits. Replaces
# rules_swift's build file (bazel/patches/rules_swift_swift_protobuf_version.patch).

load("@rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@rules_swift//swift:swift_library.bzl", "swift_library")

_COPTS = [
    "-swift-version",
    "6",
    "-enable-upcoming-feature",
    "ExistentialAny",
    "-DBinaryDelimitedStreams",
    "-DFieldMaskUtilities",
]

swift_library(
    name = "SwiftProtobuf",
    srcs = glob(["Sources/SwiftProtobuf/*.swift"]),
    copts = _COPTS,
    module_name = "SwiftProtobuf",
    package_name = "SwiftProtobuf",
    visibility = ["//visibility:public"],
)

swift_library(
    name = "SwiftProtobufPluginLibrary",
    srcs = glob(["Sources/SwiftProtobufPluginLibrary/*.swift"]),
    copts = _COPTS,
    module_name = "SwiftProtobufPluginLibrary",
    package_name = "SwiftProtobuf",
    visibility = ["//visibility:public"],
    deps = [":SwiftProtobuf"],
)

swift_binary(
    name = "ProtoCompilerPlugin",
    srcs = glob(["Sources/protoc-gen-swift/*.swift"]),
    copts = _COPTS,
    package_name = "SwiftProtobuf",
    visibility = ["//visibility:public"],
    deps = [":SwiftProtobufPluginLibrary"],
)
