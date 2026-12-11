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

load("//build_defs:python.bzl", "py_binary", "py_library", "py_test")
load("//build_defs:rust.bzl", "rust_test")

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
        "//apps/aetherux/src/styles:theme.css",
        "//apps/aetherux/src/styles:theme.web.css",
        "//tools:aether_render_primitives",
    ],
    type_checking = True,
    deps = [
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

py_test(
    name = "ui_parity_test",
    srcs = ["ui_parity_test.py"],
    type_checking = True,
    deps = [":ui_parity"],
)

py_binary(
    name = "verify_transcoder_parity",
    srcs = ["verify_transcoder_parity.py"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//compilers/compose:kotlin_compiler",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    main = "verify_transcoder_parity.py",
    type_checking = True,
    deps = [
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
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
        "//compilers/compose:kotlin_compiler",
        "//compilers/jsx:route_goldens",
        "//native_views:manifests",
    ],
    main = "verify_transcoder_parity.py",
    type_checking = True,
    deps = [
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

# The same transitions intent in `.tsx`, `.kt`, `.swift` and `.dart` lowers to the same
# transition tracks (STATE_SEMANTICS.md §17, §30).
rust_test(
    name = "transitions_parity_test",
    size = "small",
    srcs = ["transitions_parity_test.rs"],
    compile_data = glob(["testdata/transitions/*"]),
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Cross-dialect parity: the same gesture physics in TSX, Compose, SwiftUI and Flutter lowers to
# the same `GestureConfig` (STATE_SEMANTICS.md §31).
rust_test(
    name = "gestures_parity_test",
    size = "small",
    srcs = ["gestures_parity_test.rs"],
    compile_data = glob(["testdata/gestures/*"]),
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Cross-dialect parity: the same bounded pinch / rotate with an end handler in TSX, Compose,
# SwiftUI and Flutter lowers to the same keys, limits and `onPinchEnd` (STATE_SEMANTICS.md §31.4).
rust_test(
    name = "transform_parity_test",
    size = "small",
    srcs = ["transform_parity_test.rs"],
    compile_data = glob(["testdata/transform/*"]),
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Cross-dialect parity: the same collapsing header in TSX, Compose, SwiftUI and Flutter lowers to
# the same config, header and scroll view (STATE_SEMANTICS.md §13).
rust_test(
    name = "collapsing_header_parity_test",
    size = "small",
    srcs = ["collapsing_header_parity_test.rs"],
    compile_data = glob(["testdata/collapsing_header/*"]),
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Cross-dialect parity: the same scroll-linked header in TSX, Compose, SwiftUI and Flutter lowers
# to the same scroll keys and paint-only readers (STATE_SEMANTICS.md §13).
rust_test(
    name = "scroll_link_parity_test",
    size = "small",
    srcs = ["scroll_link_parity_test.rs"],
    compile_data = glob(["testdata/scroll_link/*"]),
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Cross-dialect parity: the same scroll transitions in TSX and SwiftUI lower to the same per-edge
# effects (STATE_SEMANTICS.md §13).
rust_test(
    name = "scroll_transition_parity_test",
    size = "small",
    srcs = ["scroll_transition_parity_test.rs"],
    compile_data = glob(["testdata/scroll_transition/*"]),
    edition = "2021",
    deps = [
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)
