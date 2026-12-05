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

load("//build_defs:dart.bzl", "dart_library", "dart_package", "flutter_test_suite")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

dart_package(sound_null_safety = True)

filegroup(
    name = "oss_sources",
    srcs = [
        "pubspec.yaml",
    ] + glob(
        [
            "lib/**/*.dart",
            "test/**/*.dart",
        ],
    ),
)

dart_library(
    name = "aether_flutter_harness",
    srcs = [
        "lib/aether_bundle.dart",
        # `lib/camera/mobile_scanner_camera.dart` is for staged apps only: it needs
        # `package:mobile_scanner`, which the Bazel build does not have.
        "lib/camera/system_camera.dart",
        "lib/host/app_host_functions.dart",
        "lib/main.dart",
        "lib/native/native_views_registry.dart",
    ],
    required_libs = [
        "ui",
    ],
    deps = [
        "//client/flutter/sdk:aether_flutter",
        "//deps/dart:flutter",
    ],
)

flutter_test_suite(
    name = "aether_flutter_harness_test",
    srcs = ["test/aether_bundle_test.dart"],
    deps = [
        ":aether_flutter_harness",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)
