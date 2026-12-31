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

# Exporting shared Rust Core source files for platform-specific wrapper compilation

load("//build_defs:rust.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "BUILD",
    "README.md",
    "src/ast_evaluator.rs",
    "src/ast_evaluator_calls.rs",
    "src/ast_evaluator_tests.rs",
    "src/auth_state.rs",
    "src/notifications_state.rs",
    "src/boa_bootstrap_js.rs",
    "src/boa_host_callbacks.rs",
    "src/boa_native_view.rs",
    "src/boa_runtime.rs",
    "src/boa_runtime_tests.rs",
    "src/boa_worker.rs",
    "src/playback.rs",
    "src/canvas2d.rs",
    "src/canvas2d_retained.rs",
    "src/canvas2d_scene.rs",
    "src/canvas2d_svg.rs",
    "src/canvas2d_tests.rs",
    "src/cursor_codec.rs",
    "src/proto_cursor.rs",
    "src/proto_schema.rs",
    "src/proto_wire.rs",
    "src/proto_wire_tests.rs",
    "src/computed.rs",
    "src/computed_solve.rs",
    "src/computed_tests.rs",
    "src/fast_text.rs",
    "src/fast_text_cache.rs",
    "src/fast_text_node.rs",
    "src/fast_text_platform_fonts.rs",
    "src/fast_text_shaper.rs",
    "src/fast_text_tests.rs",
    "src/flat_icon.rs",
    "src/flat_ops.rs",
    "src/flat_paint.rs",
    "src/flat_paint_resolver.rs",
    "src/flat_paint_tests.rs",
    "src/flat_scene.rs",
    "src/flat_scene_builder.rs",
    "src/flat_scene_flattener.rs",
    "src/flat_scene_tests.rs",
    "src/layout_ffi.rs",
    "src/layout_solve_cache.rs",
    "src/layout_ffi_tests.rs",
    "src/layout_stream.rs",
    "src/layout_stream_tests.rs",
    "src/host_events.rs",
    "src/lazy_scroll_host.rs",
    "src/lifecycle.rs",
    "src/agent_tools.rs",
    "src/agent_tools_tests.rs",
    "src/mcp_apps.rs",
    "src/mcp_apps_tests.rs",
    "src/media_session.rs",
    "src/scroll_primitives.rs",
    "src/transitions.rs",
    "src/visibility.rs",
    "src/constants.rs",
    "src/entity_arena.rs",
    "src/entity_arena_deltas.rs",
    "src/entity_arena_tests.rs",
    "src/entity_wire_codec.rs",
    "src/host_resolver.rs",
    "src/kernels_2d.rs",
    "src/layout_cache.rs",
    "src/lib.rs",
    "src/node_attrs.rs",
    "src/platform_log.rs",
    "src/plugins.rs",
    "src/pre_derived_cache.rs",
    "src/router_and_aot.rs",
    "src/script_host_2d.rs",
    "src/script_kernels.rs",
    "src/script_module_wire.rs",
    "src/script_modules.rs",
    "src/script_modules_tests.rs",
    "src/state_store.rs",
    "src/server_commands.rs",
    "src/state_store_eval.rs",
    "src/streaming.rs",
    "src/structured_state_bench.rs",
    "src/tests.rs",
    "src/tests/canvas_tests.rs",
    "src/tests/class_binding_tests.rs",
    "src/tests/command_tests.rs",
    "src/tests/derived_layout_tests.rs",
    "src/tests/parsing_tests.rs",
    "src/tests/reactive_state_tests.rs",
    "src/tests/repeater_tests.rs",
    "src/tests/storage_and_scripting_tests.rs",
    "src/text_metrics.rs",
    "src/token_native_assets.rs",
    "src/token_resolver.rs",
    "src/token_resolver_tests.rs",
    "src/c_bridge.rs",
    "src/c_node_tree.rs",
    "src/c_fast_text_and_scene.rs",
    "src/c_node_tree_tests.rs",
    "src/c_script_modules.rs",
    "src/jni_script_modules.rs",
    "src/jni_node_tree.rs",
    "src/jni_fast_text_and_scene.rs",
    "src/upb_node_tree.rs",
    "src/upb_node_tree_edits.rs",
    "src/upb_node_tree_flat.rs",
    "src/upb_node_tree_inherit.rs",
    "src/upb_node_tree_pack.rs",
    "src/upb_node_tree_tests.rs",
    "src/upb_node_tree_tests/arena_tests.rs",
    "src/upb_node_tree_tests/edit_tests.rs",
    "src/upb_node_tree_tests/flat_coverage.rs",
    "src/upb_node_tree_tests/flat_mode_tests.rs",
    "src/upb_node_tree_tests/inherit_tests.rs",
    "src/upb_node_tree_tests/reconcile_tests.rs",
    "src/upb_node_tree_tests/render_flag_tests.rs",
    "src/upb_node_tree_tests/style_phase_tests.rs",
    "src/upb_node_tree_tests/text_tests.rs",
    "src/upb_node_tree_tests/topology_tests.rs",
    "src/upb_parser.rs",
    "src/upb_parser_tests.rs",
    "src/upb_repeater_compiled.rs",
    "src/upb_repeater_diff.rs",
    "src/upb_tree_patches.rs",
    "src/viewport_state.rs",
    "src/viewport_updates.rs",
    "src/jni_bridge.rs",
    "src/jni_onload.rs",
    "src/jni_state_and_callbacks.rs",
    "src/jni_viewport_and_cache.rs",
    "src/shared_bundle.js",
    "styles/aether-base.css",
    "styles/aether-components.css",
    "styles/aether-docs.css",
    "styles/aether-docs-theme.css",
    "styles/aether-theme.css",
    "styles/aether-theme.web.css",
    "styles/icons.json",
    "styles/tokens.json",
    "styles/tokens.map.json",
    "test/search_dashboard.pb",
    "tests/layout_solver_conformance_test.rs",
])

filegroup(
    name = "styles",
    srcs = glob(["styles/*"]),
    visibility = ["//visibility:public"],
)

# Platform-independent production Rust sources shared by the Android JNI and
# iOS/host C-ABI/UniFFI core libraries.
filegroup(
    name = "core_common_srcs",
    srcs = [
        "src/agent_tools.rs",
        "src/app_fonts.rs",
        "src/ast_evaluator.rs",
        "src/ast_evaluator_calls.rs",
        "src/auth_state.rs",
        "src/boa_bootstrap_js.rs",
        "src/boa_host_callbacks.rs",
        "src/boa_native_view.rs",
        "src/boa_runtime.rs",
        "src/boa_worker.rs",
        "src/canvas2d.rs",
        "src/canvas2d_retained.rs",
        "src/canvas2d_scene.rs",
        "src/canvas2d_svg.rs",
        "src/computed.rs",
        "src/computed_solve.rs",
        "src/constants.rs",
        "src/cursor_codec.rs",
        "src/entity_arena.rs",
        "src/entity_arena_deltas.rs",
        "src/entity_wire_codec.rs",
        "src/fast_text.rs",
        "src/fast_text_cache.rs",
        "src/fast_text_node.rs",
        "src/fast_text_platform_fonts.rs",
        "src/fast_text_shaper.rs",
        "src/flat_icon.rs",
        "src/flat_ops.rs",
        "src/flat_paint.rs",
        "src/flat_paint_resolver.rs",
        "src/flat_scene.rs",
        "src/flat_scene_builder.rs",
        "src/flat_scene_flattener.rs",
        "src/kernels_2d.rs",
        "src/layout_cache.rs",
        "src/layout_ffi.rs",
        "src/layout_solve_cache.rs",
        "src/layout_stream.rs",
        "src/host_events.rs",
        "src/lazy_scroll_host.rs",
        "src/lib.rs",
        "src/lifecycle.rs",
        "src/mcp_apps.rs",
        "src/media_session.rs",
        "src/node_attrs.rs",
        "src/notifications_state.rs",
        "src/platform_log.rs",
        "src/playback.rs",
        "src/plugins.rs",
        "src/pre_derived_cache.rs",
        "src/proto_cursor.rs",
        "src/proto_schema.rs",
        "src/proto_wire.rs",
        "src/router_and_aot.rs",
        "src/script_host_2d.rs",
        "src/script_kernels.rs",
        "src/script_module_wire.rs",
        "src/script_modules.rs",
        "src/scroll_primitives.rs",
        "src/server_commands.rs",
        "src/state_store.rs",
        "src/state_store_eval.rs",
        "src/text_metrics.rs",
        "src/token_native_assets.rs",
        "src/token_resolver.rs",
        "src/transitions.rs",
        "src/upb_node_tree.rs",
        "src/upb_node_tree_edits.rs",
        "src/upb_node_tree_flat.rs",
        "src/upb_node_tree_inherit.rs",
        "src/upb_node_tree_pack.rs",
        "src/upb_parser.rs",
        "src/upb_repeater_compiled.rs",
        "src/upb_repeater_diff.rs",
        "src/upb_tree_patches.rs",
        "src/viewport_state.rs",
        "src/viewport_updates.rs",
        "src/visibility.rs",
    ],
    visibility = ["//visibility:public"],
)

# Android JNI bridge sources (`#[cfg(jni)]`).
filegroup(
    name = "core_jni_srcs",
    srcs = [
        "src/jni_bridge.rs",
        "src/jni_fast_text_and_scene.rs",
        "src/jni_node_tree.rs",
        "src/jni_onload.rs",
        "src/jni_script_modules.rs",
        "src/jni_state_and_callbacks.rs",
        "src/jni_viewport_and_cache.rs",
    ],
    visibility = ["//visibility:public"],
)

# iOS/macOS/C-ABI tree navigation and lifecycle sources (`#[cfg(not(jni))]`).
filegroup(
    name = "core_c_abi_srcs",
    srcs = [
        "src/c_bridge.rs",
        "src/c_fast_text_and_scene.rs",
        "src/c_node_tree.rs",
        "src/c_script_modules.rs",
    ],
    visibility = ["//visibility:public"],
)

# Platform-independent unit test sources compiled into `core` test targets.
filegroup(
    name = "core_common_test_srcs",
    srcs = [
        "src/agent_tools_tests.rs",
        "src/ast_evaluator_tests.rs",
        "src/boa_runtime_tests.rs",
        "src/canvas2d_tests.rs",
        "src/computed_tests.rs",
        "src/entity_arena_tests.rs",
        "src/fast_text_tests.rs",
        "src/flat_paint_tests.rs",
        "src/flat_scene_tests.rs",
        "src/layout_ffi_tests.rs",
        "src/layout_stream_tests.rs",
        "src/mcp_apps_tests.rs",
        "src/proto_wire_tests.rs",
        "src/script_modules_tests.rs",
        "src/structured_state_bench.rs",
        "src/tests.rs",
        "src/tests/canvas_tests.rs",
        "src/tests/class_binding_tests.rs",
        "src/tests/command_tests.rs",
        "src/tests/derived_layout_tests.rs",
        "src/tests/parsing_tests.rs",
        "src/tests/reactive_state_tests.rs",
        "src/tests/repeater_tests.rs",
        "src/tests/storage_and_scripting_tests.rs",
        "src/token_resolver_tests.rs",
        "src/upb_node_tree_tests.rs",
        "src/upb_node_tree_tests/arena_tests.rs",
        "src/upb_node_tree_tests/edit_tests.rs",
        "src/upb_node_tree_tests/flat_coverage.rs",
        "src/upb_node_tree_tests/flat_mode_tests.rs",
        "src/upb_node_tree_tests/inherit_tests.rs",
        "src/upb_node_tree_tests/reconcile_tests.rs",
        "src/upb_node_tree_tests/render_flag_tests.rs",
        "src/upb_node_tree_tests/style_phase_tests.rs",
        "src/upb_node_tree_tests/text_tests.rs",
        "src/upb_node_tree_tests/topology_tests.rs",
        "src/upb_parser_tests.rs",
    ],
    visibility = ["//visibility:public"],
)

# C-ABI unit test sources (`#[cfg(not(jni))]`).
filegroup(
    name = "core_c_abi_test_srcs",
    srcs = [
        "src/c_node_tree_tests.rs",
    ],
    visibility = ["//visibility:public"],
)

rust_library(
    name = "aether_build_version",
    srcs = [":src/build_version.rs"],
    edition = "2021",
)

genrule(
    name = "generate_build_version",
    srcs = [
        "//protocol:layout.proto",
        "src/auth_state.rs",
        "src/notifications_state.rs",
        "src/layout_cache.rs",
        "src/lib.rs",
        "src/node_attrs.rs",
        "src/pre_derived_cache.rs",
        "src/router_and_aot.rs",
        "src/state_store.rs",
        "src/server_commands.rs",
        "src/state_store_eval.rs",
        "src/upb_parser.rs",
        "src/upb_repeater_compiled.rs",
        "src/upb_repeater_diff.rs",
        "src/upb_tree_patches.rs",
        "src/viewport_state.rs",
        "src/viewport_updates.rs",
    ],
    outs = ["src/build_version.rs"],
    cmd = """
    # Sort sources alphabetically to ensure stable cat order
    SORTED_SRCS=$$(echo $(SRCS) | tr ' ' '\\n' | sort)
    # md5sum on Linux, /sbin/md5 on macOS (outside the action PATH): the same digest.
    if command -v md5sum >/dev/null; then MD5=md5sum; else MD5='/sbin/md5 -r'; fi
    HASH=$$(cat $$SORTED_SRCS | $$MD5 | cut -d' ' -f1)
    echo '// Auto-generated. Do not edit.' > $@
    echo 'pub const WORKSPACE_BUILD_ID: &str = "'$$HASH'";' >> $@
    echo 'pub const DEV_MAGIC_MARKER: [u8; 4] = [0xAE, 0x0B, 0x1D, 0x1D];' >> $@
    """,
)

# Generates the Rust JNI and C ABI node accessors from layout.proto at build
# time and verifies hand-written C ABI / Swift enum mirror parity.
genrule(
    name = "generate_node_accessors",
    srcs = [
        "//protocol:layout.proto",
        # Hand-written C ABI, verified for symbol parity.
        "src/c_node_tree.rs",
        "src/c_fast_text_and_scene.rs",
        "src/entity_arena.rs",
        "//client/ios/swiftui:sdk/UpbTree.swift",
        # Hand-mirrored proto enums, verified against layout.proto.
        "//client/ios/swiftui:sdk/UpbTreeControls.swift",
    ],
    outs = [
        "src/jni_node_accessors.rs",
        "src/c_node_accessors.rs",
        "src/node_shallow_copy.rs",
    ],
    cmd = "$(execpath //tools:gen_node_accessors) " +
          "--proto $(location //protocol:layout.proto) " +
          "--rust_out $(location src/jni_node_accessors.rs) " +
          "--rust_c_out $(location src/c_node_accessors.rs) " +
          "--rust_shallow_copy_out $(location src/node_shallow_copy.rs) " +
          "--kotlin_bridge_out $(@D)/unused_bridge.kt " +
          "--kotlin_node_out $(@D)/unused_node.kt " +
          "--swift_bridge_out $(@D)/unused_bridge.swift " +
          "--swift_node_out $(@D)/unused_node.swift " +
          "--handwritten_rust $(location src/c_node_tree.rs) " +
          "--handwritten_rust $(location src/c_fast_text_and_scene.rs) " +
          "--handwritten_rust $(location src/entity_arena.rs) " +
          "--handwritten_swift $(location //client/ios/swiftui:sdk/UpbTree.swift) " +
          "--swift_enum_mirrors $(location //client/ios/swiftui:sdk/UpbTreeControls.swift)",
    tools = ["//tools:gen_node_accessors"],
    visibility = ["//visibility:public"],
)

rust_library(
    name = "aether_host_resolver",
    srcs = [
        "src/host_resolver.rs",
    ],
    crate_root = "src/host_resolver.rs",
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
    ],
)

rust_test(
    name = "aether_host_resolver_test",
    srcs = [
        "src/host_resolver.rs",
    ],
    crate_root = "src/host_resolver.rs",
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
    ],
)

# Real fonts for FastText in the core tests, read from runfiles by `fast_text.rs`
# (`HERMETIC_PRIMARY_FONTS` / `HERMETIC_FALLBACK_FONTS`; keep the lists in sync). Without them
# FastText measures with synthetic per-character widths and no face has any coverage. All from
# public packages: static Roboto, and Google Fonts' Noto (variable faces, set to each weight).
filegroup(
    name = "hermetic_test_fonts",
    srcs = [
        "//fonts:NotoSansMono[wdth,wght].ttf",
        "//fonts:NotoSerif[wdth,wght].ttf",
        "//fonts:Roboto-Bold.ttf",
        "//fonts:Roboto-Italic.ttf",
        "//fonts:Roboto-Medium.ttf",
        "//fonts:Roboto-Regular.ttf",
        "//conformance:test_sans_fonts",
        # The font fallback chain (Android `fonts.xml` order): per-locale CJK faces, and
        # Noto Color Emoji (with monochrome Noto Emoji as fallback).
        "//fonts:NotoNaskhArabic[wght].ttf",
        "//fonts:NotoSansHebrew[wdth,wght].ttf",
        "//fonts:NotoSansJP[wght].ttf",
        "//fonts:NotoSansKR[wght].ttf",
        "//fonts:NotoSansSC[wght].ttf",
        "//fonts:NotoSansTC[wght].ttf",
        "//fonts:NotoSansMath-Regular.ttf",
        "//fonts:NotoSansSymbols[wght].ttf",
        "//fonts:NotoSansSymbols2-Regular.ttf",
        "//fonts:NotoColorEmoji.ttf",
        "//fonts:NotoEmoji[wght].ttf",
        # Their licenses, which ship with them (tools/package_distribution.py).
        "//fonts:LICENSE-Apache.txt",
        "//fonts:LICENSE-OFL.txt",
        "//fonts:README.md",
    ],
    visibility = ["//visibility:public"],
)

rust_test(
    name = "aether_core_test",
    compile_data = [
        ":src/c_node_accessors.rs",
        ":src/node_shallow_copy.rs",
        # Not compiled into this crate (it is JNI-only), but read as text by
        # `jni_bridge_declares_no_panic_sites` so the no-panic rule at the FFI
        # boundary has an actual regression guard.
        ":src/jni_bridge.rs",
        ":src/jni_onload.rs",
        ":src/jni_state_and_callbacks.rs",
        ":src/jni_viewport_and_cache.rs",
        # Loaded by the Boa execution test the way a shell loads it.
        ":src/shared_bundle.js",
        "test/search_dashboard.pb",
        # Cross-platform state semantics corpus (`upb_parser.rs`,
        # `state_semantics_conformance`).
        "//conformance:testdata/state_semantics_corpus.json",
        # Cross-platform agent tools corpus (`agent_tools_tests.rs`).
        "//conformance:testdata/agent_tools_corpus.json",
        # Cross-platform auth account reset corpus (`auth_state.rs`).
        "//conformance:testdata/auth_account_reset_corpus.json",
        # Cross-platform notification tap-routing corpus (`notifications_state.rs`).
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        # The shared animation playback corpus (`playback.rs`).
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/media_session_corpus.json",
        # The shared transition vectors (`transitions.rs`).
        "//conformance:testdata/transition_vectors.json",
        "//conformance:testdata/canvas_budget_corpus.json",
    ],
    crate = "//client/core/ios:aether_client_core_shared",
    crate_features = [
        "boa_scripting",
        "jit_resolver",
        "uniffi_bindings",
    ],
    data = [
        "src/shared_bundle.js",
        "//tools:testing/testdata/expression_test_cases.json",
        # The binding-language conformance corpus and its listed gaps
        # (`ast_evaluator.rs`, `mod conformance`).
        "//compilers/jsx:conformance",
        # Every ScrollView's lazy-scroll decision over the golden routes
        # (`lazy_scroll_host.rs`, `mod golden`).
        "test/search_dashboard.pb",
        "//compilers/jsx:route_goldens",
        # The same routes linked as native clients receive them, for the tests that mount them.
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/lazy_scroll_plans.json",
        # The app rules the web SSR resolves classes with (`mod golden`).
        "//apps/aetherux/src/styles:global.css",
        ":hermetic_test_fonts",
    ],
    # Tests share the core's process-wide state (the token resolver and style
    # table, the entity arena, the script worker), which most of them write, so
    # they run one at a time.
    env = {"RUST_TEST_THREADS": "1"},
    rustc_env = {
        "AGENT_TOOLS_CORPUS_JSON": "$(execpath //conformance:testdata/agent_tools_corpus.json)",
        "AUTH_ACCOUNT_RESET_CORPUS_JSON": "$(execpath //conformance:testdata/auth_account_reset_corpus.json)",
        "NOTIFICATIONS_TAP_ROUTING_CORPUS_JSON": "$(execpath //conformance:testdata/notifications_tap_routing_corpus.json)",
        "C_NODE_ACCESSORS_RS": "$(execpath :src/c_node_accessors.rs)",
        "NODE_SHALLOW_COPY_RS": "$(execpath :src/node_shallow_copy.rs)",
        "STATE_SEMANTICS_CORPUS_JSON": "$(execpath //conformance:testdata/state_semantics_corpus.json)",
        "MEDIA_SESSION_CORPUS_JSON": "$(execpath //conformance:testdata/media_session_corpus.json)",
        "PLAYBACK_CORPUS_JSON": "$(execpath //conformance:testdata/playback_corpus.json)",
        "TRANSITION_VECTORS_JSON": "$(execpath //conformance:testdata/transition_vectors.json)",
        "CANVAS_BUDGET_CORPUS_JSON": "$(execpath //conformance:testdata/canvas_budget_corpus.json)",
    },
    rustc_flags = [
        "-Cpanic=unwind",
    ],
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//compilers/jsx:aether_compiler",
        "//compilers/styles:aether_styles",
        "//deps/rust:serde",
        "//deps/rust:tempfile",
    ],
)

# Phase 2b: style linker -> UpbNodeTree -> `computed.rs` adapter -> layout solver,
# against the headless-Chromium bounds of the flex corpus (Tier A at 0.01 dp;
# Tier B golden routes must lay out without non-finite frames).
rust_test(
    name = "layout_solver_conformance_test",
    srcs = ["tests/layout_solver_conformance_test.rs"],
    compile_data = ["//conformance:testdata/flex_layout_corpus.json"],
    data = [
        "test/search_dashboard.pb",
        "//compilers/jsx:route_goldens",
    ],
    edition = "2021",
    deps = [
        "//client/core/ios:aether_client_core_shared",
        "//client/web/ssr:aether_web_ssr",
        "//compilers/styles:aether_styles",
        "//core/layout_solver:aether_layout_solver",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
