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

load(
    "@rules_python//python:defs.bzl",
    "py_binary",
    "py_test",
    "py_library",
)

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

licenses(["notice"])

# Shared UIScreen IR normalization, structural diff and ratchet used by the
# Compose, SwiftUI and Flutter parity tests.
py_library(
    name = "ui_parity",
    srcs = ["ui_parity.py"],
    # The rendered-parity check renders screens with the app stylesheet.
    data = [
        "//apps/aetherux/src/styles:global.css",
        "//tools:aether_render_primitives",
    ],
    deps = [
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)

py_test(
    name = "ui_parity_test",
    srcs = ["ui_parity_test.py"],
    deps = [":ui_parity"],
)

py_binary(
    name = "verify_transcoder_parity",
    srcs = ["verify_transcoder_parity.py"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//compilers/jsx:route_goldens",
        "//compilers/kt:kotlin_compiler",
        "//native_views:manifests",
    ],
    main = "verify_transcoder_parity.py",
    deps = [
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)

py_test(
    name = "verify_transcoder_parity_test",
    size = "medium",
    srcs = ["verify_transcoder_parity.py"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//compilers/kt:kotlin_compiler",
        "//native_views:manifests",
    ],
    main = "verify_transcoder_parity.py",
    deps = [
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)

py_test(
    name = "verify_k2_upb_parity_burndown_test",
    size = "medium",
    srcs = ["verify_transcoder_parity.py"],
    args = [
        "--backend=both",
        "--k2-upb-burndown",
    ],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
        "//compilers/kt:kotlin_compiler",
        "//native_views:manifests",
    ],
    main = "verify_transcoder_parity.py",
    deps = [
        "//protocol:layout_py_pb2",
        "//net/proto2/python/public",
    ],
)
