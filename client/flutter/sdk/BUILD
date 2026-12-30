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

load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:dart.bzl", "dart_library", "dart_native_asset", "dart_package", "dart_vm_test", "flutter_test_suite")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "BUILD",
    "lib/src/widgets/catalog_icon_data.dart",
    "test/testdata/raster_fingerprints.json",
    "test/testdata/visual_style_zoo_flutter_allowlist.json",
])

dart_package(sound_null_safety = True)

filegroup(
    name = "oss_sources",
    srcs = ["pubspec.yaml"] + glob(
        [
            "hook/**/*.dart",
            "lib/**/*.dart",
            "test/**/*.dart",
        ],
    ),
)

cc_library(
    name = "aether_client_core_flutter_native_lib",
    linkopts = select({
        "//build_defs:apple": ["-Wl,-all_load"],
        "//conditions:default": ["-Wl,--undefined-glob=c_*"],
    }),
    deps = [
        "//client/core/flutter:aether_client_core_flutter_lib",
    ],
    alwayslink = True,
)

dart_native_asset(
    name = "aether_client_core_flutter_asset",
    asset_id = "package:aether_flutter/aether_client_core_flutter",
    force_dynamic_link = select({
        "//build_defs:ios": False,
        "//conditions:default": True,
    }),
    deps = [":aether_client_core_flutter_native_lib"],
)

genrule(
    name = "generate_dart_node_accessors",
    srcs = [
        "lib/src/ffi/core_bridge.dart",
        "lib/src/ffi/upb_tree.dart",
        "//client/core/flutter:src/lib.rs",
        "//core:src/c_bridge.rs",
        "//core:src/c_fast_text_and_scene.rs",
        "//core:src/c_node_tree.rs",
        "//core:src/entity_arena.rs",
        "//protocol:layout.proto",
        "//tools:gen_node_accessors.py",
    ],
    outs = [
        "lib/src/ffi/upb_node_bridge.g.dart",
        "lib/src/ffi/upb_node.g.dart",
    ],
    cmd = "$(execpath //client/flutter/tools:gen_dart_accessors) " +
          "--proto $(execpath //protocol:layout.proto) " +
          "--shared_codegen $(execpath //tools:gen_node_accessors.py) " +
          "--dart_bridge_out $(execpath lib/src/ffi/upb_node_bridge.g.dart) " +
          "--dart_node_out $(execpath lib/src/ffi/upb_node.g.dart) " +
          "--handwritten_rust $(execpath //client/core/flutter:src/lib.rs) " +
          "--handwritten_rust $(execpath //core:src/c_bridge.rs) " +
          "--handwritten_rust $(execpath //core:src/c_node_tree.rs) " +
          "--handwritten_rust $(execpath //core:src/c_fast_text_and_scene.rs) " +
          "--handwritten_rust $(execpath //core:src/entity_arena.rs) " +
          "--handwritten_dart $(execpath lib/src/ffi/core_bridge.dart) " +
          "--handwritten_dart $(execpath lib/src/ffi/upb_tree.dart)",
    tools = [
        "//client/flutter/tools:gen_dart_accessors",
    ],
)

_CORE_SRCS = [
    "lib/aether_flutter_core.dart",
    "lib/src/ffi/core_bridge.dart",
    "lib/src/ffi/upb_ffi_utils.dart",
    "lib/src/ffi/upb_tree.dart",
    "lib/src/layout/lazy_scroll_planner.dart",
    "lib/src/network/network_client.dart",
    "lib/src/network/layout_stream.dart",
    "lib/src/network/sse_client.dart",
    "lib/src/protocol/client_protocol.dart",
    "lib/src/protocol/http_errors.dart",
    "lib/src/protocol/locale_tags.dart",
    "lib/src/protocol/transport_delegate.dart",
    "lib/src/security/route_trust.dart",
    "lib/src/state/observable_state_store.dart",
    "lib/src/state/state_write_gate.dart",
    "lib/src/state/storage_adapter.dart",
    ":lib/src/ffi/upb_node.g.dart",
    ":lib/src/ffi/upb_node_bridge.g.dart",
]

dart_library(
    name = "aether_flutter_core",
    srcs = _CORE_SRCS,
    native_assets = [":aether_client_core_flutter_asset"],
    required_libs = [
        "ffi",
        "io",
        "isolate",
    ],
    deps = [
        "//deps/dart:ffi",
    ],
)

dart_library(
    name = "aether_web",
    srcs = [
        "lib/aether_web.dart",
        "lib/src/web/web_viewport.dart",
        "lib/src/web/web_viewport_stub.dart",
        "lib/src/web/web_viewport_web.dart",
    ],
    conditional_srcs = {
        "js_interop_exclude": ["lib/src/web/web_viewport_stub.dart"],
        "js_interop_include": ["lib/src/web/web_viewport_web.dart"],
    },
    required_libs = [
        "ui",
    ],
    deps = [
        "//deps/dart:flutter",
    ],
)

dart_library(
    name = "aether_flutter",
    srcs = _CORE_SRCS + [
        "lib/aether_flutter.dart",
        "lib/aether_web.dart",
        "lib/src/layout/flex_layout.dart",
        "lib/src/mcp/agent_tool_bridge.dart",
        "lib/src/mcp/mcp_app_host.dart",
        "lib/src/native_views/native_view_registry.dart",
        "lib/src/security/untrusted_dialog.dart",
        "lib/src/state/state_bridge.dart",
        "lib/src/web/web_viewport.dart",
        "lib/src/web/web_viewport_stub.dart",
        "lib/src/web/web_viewport_web.dart",
        "lib/src/widgets/action_dispatcher.dart",
        "lib/src/widgets/aether_host.dart",
        "lib/src/widgets/auth_offline_telemetry.dart",
        "lib/src/widgets/blob_registry.dart",
        "lib/src/widgets/cached_image.dart",
        "lib/src/widgets/catalog_icon_data.dart",
        "lib/src/widgets/collapsing_header.dart",
        "lib/src/widgets/fonts.dart",
        "lib/src/widgets/form_components.dart",
        "lib/src/widgets/gesture_physics.dart",
        "lib/src/widgets/html_renderer.dart",
        "lib/src/widgets/lazy_view.dart",
        "lib/src/widgets/lazy_view_loading.dart",
        "lib/src/widgets/media_playback.dart",
        "lib/src/widgets/node_accessibility.dart",
        "lib/src/widgets/node_gestures.dart",
        "lib/src/widgets/node_renderer.dart",
        "lib/src/widgets/node_style.dart",
        "lib/src/widgets/runtime_controller.dart",
        "lib/src/widgets/scroll_primitives.dart",
        "lib/src/widgets/scroll_transition.dart",
        "lib/src/widgets/transitions.dart",
        "lib/src/widgets/visibility.dart",
    ],
    conditional_srcs = {
        "js_interop_exclude": ["lib/src/web/web_viewport_stub.dart"],
        "js_interop_include": ["lib/src/web/web_viewport_web.dart"],
    },
    native_assets = [":aether_client_core_flutter_asset"],
    required_libs = [
        "ffi",
        "io",
        "isolate",
        "ui",
    ],
    deps = [
        "//deps/dart:ffi",
        "//deps/dart:flutter",
        "//deps/dart:flutter_cupertino",
        "//deps/dart:flutter_material",
        "//deps/dart:webview_flutter",
    ],
)

dart_vm_test(
    name = "m0_ffi_bridge_test",
    size = "small",
    data = [
        "//compilers/jsx:route_goldens_native",
    ],
    link_native_deps = False,
    script_suite = ["test/m0_ffi_bridge_test.dart"],
    deps = [
        ":aether_flutter_core",
        "//deps/dart:ffi",
        "//deps/dart:test",
    ],
)

dart_vm_test(
    name = "m1_protocol_and_state_test",
    size = "small",
    data = [
        "//conformance:testdata/state_semantics_corpus.json",
    ],
    link_native_deps = False,
    script_suite = ["test/m1_protocol_and_state_test.dart"],
    deps = [
        ":aether_flutter_core",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:test",
    ],
)

flutter_test_suite(
    name = "m1_widget_and_layout_test",
    srcs = ["test/m1_widget_and_layout_test.dart"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
        "//conformance:testdata/visual_style_zoo_corpus.json",
        "//core:hermetic_test_fonts",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_cupertino",
        "//deps/dart:flutter_material",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "m3_network_and_brownfield_test",
    srcs = ["test/m3_network_and_brownfield_test.dart"],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

# Runs every case of the cross-platform behavior corpus against the Flutter
# runtime, like `//client/android/compose:aether_client_conformance_test` and
# `//client/ios/swiftui:aether_client_conformance_test`.
flutter_test_suite(
    name = "client_conformance_test",
    srcs = ["test/client_conformance_test.dart"],
    data = [
        "//conformance:testdata/client_behavior_corpus.json",
    ],
    deps = [
        ":aether_flutter",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

# Runs every case of the cross-platform accessibility corpus on both Material
# and Cupertino, like `//client/android/compose:a11y_conformance_test` and
# `//client/ios/swiftui:aether_a11y_conformance_test`.
flutter_test_suite(
    name = "a11y_conformance_test",
    srcs = ["test/a11y_conformance_test.dart"],
    data = [
        "//conformance:testdata/a11y_conformance_allowlist.json",
        "//conformance:testdata/a11y_conformance_corpus.json",
        "//core:hermetic_test_fonts",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_cupertino",
        "//deps/dart:flutter_material",
        "//deps/dart:flutter_test",
    ],
)

# Drives the real compiled aetherux lessons through taps, typing and drags on
# both Material and Cupertino, and writes mid-flow screenshots
# (`aetherux_flow_*.png`) to the undeclared test outputs.
flutter_test_suite(
    name = "route_interaction_test",
    srcs = ["test/route_interaction_test.dart"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//compilers/jsx:route_goldens_native",
        "//core:hermetic_test_fonts",
    ],
    deps = [
        ":aether_flutter",
        "//deps/dart:flutter",
        "//deps/dart:flutter_cupertino",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "phase4_layout_scroll_gestures_test",
    srcs = ["test/phase4_layout_scroll_gestures_test.dart"],
    data = [
        "//apps/aetherux:corpus_sources",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/flex_layout_corpus.json",
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
        "//core:test/search_dashboard.pb",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "phase5_forms_media_html_test",
    srcs = ["test/phase5_forms_media_html_test.dart"],
    data = [
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/playback_corpus.json",
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_material",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "phase6_auth_offline_telemetry_test",
    srcs = ["test/phase6_auth_offline_telemetry_test.dart"],
    data = [
        "//conformance:testdata/auth_account_reset_corpus.json",
        "//conformance:testdata/auth_attachment_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "layout_stream_test",
    srcs = ["test/layout_stream_test.dart"],
    data = [
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "lazy_view_test",
    srcs = ["test/lazy_view_test.dart"],
    data = [
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "agent_tool_bridge_test",
    srcs = ["test/agent_tool_bridge_test.dart"],
    data = [
        "//conformance:testdata/agent_tools_corpus.json",
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "mcp_app_host_test",
    srcs = ["test/mcp_app_host_test.dart"],
    data = [
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "render_parity_test",
    srcs = ["test/render_parity_test.dart"],
    data = [
        "test/testdata/raster_fingerprints.json",
        "test/testdata/visual_style_zoo_flutter_allowlist.json",
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/flex_layout_corpus.json",
        "//conformance:testdata/golden_routes_rgba.json",
        "//conformance:testdata/mobile_layout_bounds_allowlist.json",
        "//conformance:testdata/mobile_layout_bounds_golden.json",
        "//conformance:testdata/visual_style_zoo_corpus.json",
        "//conformance:testdata/visual_style_zoo_rgba.json",
        "//core:hermetic_test_fonts",
        "//core:styles/tokens.json",
        "//core:test/search_dashboard.pb",
    ],
    deps = [
        ":aether_flutter",
        "//client/flutter/devtools:aether_flutter_devtools",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)

flutter_test_suite(
    name = "client_render_benchmark_test",
    size = "large",
    srcs = ["test/client_render_benchmark_test.dart"],
    data = [
        "//compilers/jsx:route_goldens_native",
        "//core:hermetic_test_fonts",
        "//core:test/search_dashboard.pb",
    ],
    deps = [
        ":aether_flutter",
        "//deps/dart:flutter",
        "//deps/dart:flutter_test",
    ],
)
