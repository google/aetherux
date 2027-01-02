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

load("//build_defs:config.bzl", "project_path")
load("//build_defs:python.bzl", "py_binary", "py_library", "py_test")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

py_library(
    name = "package_distribution",
    srcs = ["package_distribution.py"],
    type_checking = True,
)

py_library(
    name = "package_npm",
    srcs = ["package_npm.py"],
    type_checking = True,
)

# Publishes a release's npm packages and crates (.github/workflows/release.yml).
py_library(
    name = "publish_packages",
    srcs = ["publish_packages.py"],
    type_checking = True,
)

py_library(
    name = "developer_sync",
    srcs = ["developer_sync.py"],
    type_checking = True,
)

py_library(
    name = "benchmark",
    srcs = ["benchmark.py"],
    type_checking = True,
)

py_binary(
    name = "check_runtime_sizes",
    srcs = ["check_runtime_sizes.py"],
    main = "check_runtime_sizes.py",
    type_checking = True,
)

# `rust_shared_library` targets do not populate `DefaultInfo` runfiles when
# listed directly in `py_test.data`; staging them through a `genrule` materializes
# real files in the test's runfiles tree.
genrule(
    name = "stage_runtime_shared_libs",
    testonly = True,
    srcs = [
        "//client/core/android:aether_client_core_shared",
        "//client/core/android:aether_client_core_shared_lean",
        "//client/core/flutter:aether_client_core_flutter",
        "//client/core/flutter:aether_client_core_flutter_lean",
    ],
    outs = [
        "staged_libs/libaether_client_core_shared.so",
        "staged_libs/libaether_client_core_shared_lean.so",
        "staged_libs/libaether_client_core_flutter.so",
        "staged_libs/libaether_client_core_flutter_lean.so",
    ],
    cmd = """
mkdir -p $(RULEDIR)/staged_libs
cp $(execpath //client/core/android:aether_client_core_shared) $(RULEDIR)/staged_libs/libaether_client_core_shared.so
cp $(execpath //client/core/android:aether_client_core_shared_lean) $(RULEDIR)/staged_libs/libaether_client_core_shared_lean.so
cp $(execpath //client/core/flutter:aether_client_core_flutter) $(RULEDIR)/staged_libs/libaether_client_core_flutter.so
cp $(execpath //client/core/flutter:aether_client_core_flutter_lean) $(RULEDIR)/staged_libs/libaether_client_core_flutter_lean.so
""",
)

# Enforces two-way size ratchets over core and platform SDK sources, core crate
# dependency allowlists, binary-shrinking flags, built shared libraries, and
# localized benchmark documentation (`why.md` and `react_native.md`).
py_test(
    name = "runtime_size_ratchet_test",
    size = "medium",
    srcs = ["testing/runtime_size_ratchet_test.py"],
    data = [
        "check_runtime_sizes.py",
        "testdata/runtime_size_ledger.json",
        ":stage_runtime_shared_libs",
        "//:README.md",
        "//:defs.bzl",
        "//:llms.txt",
        "//:packaging/npm/README.md",
        "//apps/aetherux:docs_markdown",
        "//bindings/react_native:oss_sources",
        "//client/android/compose:generate_kotlin_node_accessors",
        "//client/android/compose:proguard-rules.pro",
        "//client/android/compose:sdk_sources",
        "//client/core/android:BUILD",
        "//client/core/flutter:BUILD",
        "//client/core/ios:BUILD",
        "//client/flutter/sdk:oss_sources",
        "//client/ios/swiftui:BUILD",
        "//client/ios/swiftui:sdk_swift_sources",
        "//client/web/runtime/plan:testdata/size_ledger.json",
        "//core:BUILD",
        "//core:core_c_abi_srcs",
        "//core:core_common_srcs",
        "//core:core_jni_srcs",
        "//core:generate_node_accessors",
    ],
    main = "testing/runtime_size_ratchet_test.py",
    type_checking = True,
)

py_library(
    name = "scaffolder",
    srcs = ["scaffolder.py"],
    data = [
        "//client/flutter/harness:oss_sources",
        "//client/flutter/tools:stage_flutter.py",
        "//skills:skills_files",
    ],
    imports = ["."],
    type_checking = True,
    deps = [
        ":agent_tools_codegen",
        ":icon_generator",
        ":native_view_packages",
    ],
)

# Native view packages (native_views/README.md): manifests, resolution,
# aether.lock.json, client_versions.json reconciliation and registries.
py_library(
    name = "native_view_packages",
    srcs = ["native_view_packages.py"],
    imports = ["."],
    type_checking = True,
)

# `stage-web`: the hermetic web staging step of `aether_app_dist` (defs.bzl).
py_binary(
    name = "native_view_stager",
    srcs = ["native_view_packages.py"],
    data = [
        "//native_views:packages",
    ],
    main = "native_view_packages.py",
    type_checking = True,
)

# The first-party manifests are data so every in-tree package is loaded and
# validated by the test.
py_test(
    name = "native_view_packages_test",
    srcs = ["testing/native_view_packages_test.py"],
    data = [
        "native_view_packages.py",
        "//native_views:packages",
    ],
    main = "testing/native_view_packages_test.py",
    type_checking = True,
)

# Release packaging: bundled fonts, font packs, flavors, checksums.
py_test(
    name = "package_distribution_test",
    srcs = ["testing/package_distribution_test.py"],
    data = [
        "package_distribution.py",
        "//:packaging/mcp/aether",
        "//core:src/fast_text.rs",
    ] + glob(["fit/harnesses/*"]),
    main = "testing/package_distribution_test.py",
    type_checking = True,
)

# The @aetherux/mcp npm packages built from Aether MCP tarballs.
py_test(
    name = "package_npm_test",
    srcs = ["testing/package_npm_test.py"],
    data = [
        "package_npm.py",
        "//:LICENSE",
        "//:packaging/npm/README.md",
        "//:packaging/npm/aether-mcp.js",
    ],
    main = "testing/package_npm_test.py",
    type_checking = True,
)

# What the dev server's terminal QR code encodes (`AETHER_QR_FORMAT`).
py_test(
    name = "dev_runner_qr_test",
    srcs = ["testing/dev_runner_qr_test.py"],
    data = [
        "build_common.py",
        "dev_runner.py",
    ],
    main = "testing/dev_runner_qr_test.py",
    type_checking = True,
)

py_test(
    name = "aether_logs_test",
    srcs = ["testing/aether_logs_test.py"],
    data = ["aether_logs.py"],
    main = "testing/aether_logs_test.py",
    type_checking = True,
)

py_test(
    name = "bin_aether_optimize_for_test",
    srcs = ["testing/bin_aether_optimize_for_test.py"],
    data = ["//:oss_root_files"],
    main = "testing/bin_aether_optimize_for_test.py",
    type_checking = True,
)

py_test(
    name = "bin_aether_quoting_test",
    srcs = ["testing/bin_aether_quoting_test.py"],
    data = ["//:oss_root_files"],
    main = "testing/bin_aether_quoting_test.py",
    type_checking = True,
)

# Which files `check_dart_format.py` formats, and how.
py_test(
    name = "check_dart_format_test",
    srcs = ["testing/check_dart_format_test.py"],
    data = ["check_dart_format.py"],
    main = "testing/check_dart_format_test.py",
    type_checking = True,
)

py_test(
    name = "ci_scripts_test",
    srcs = ["testing/ci_scripts_test.py"],
    data = ["//:oss_root_files"],
    main = "testing/ci_scripts_test.py",
    type_checking = True,
)

py_test(
    name = "install_sh_test",
    srcs = ["testing/install_sh_test.py"],
    data = ["//:oss_root_files"],
    main = "testing/install_sh_test.py",
    type_checking = True,
)

py_test(
    name = "bin_aether_test",
    srcs = ["testing/bin_aether_test.py"],
    data = ["//:oss_root_files"],
    main = "testing/bin_aether_test.py",
    type_checking = True,
)

# Scaffolder (Android / iOS) and build_app (web) staging driven by the resolver.
py_test(
    name = "native_view_staging_test",
    srcs = ["testing/native_view_staging_test.py"],
    data = [
        "agent_tools_codegen.py",
        "build_app.py",
        "build_common.py",
        "icon_generator.py",
        "native_view_packages.py",
        "scaffolder.py",
        # The real harness templates, so open-link staging is checked against what ships.
        "//apps/templates/blank:template_sources",
        "//client/android/compose:cast/src/com/google/aetherux/cast/MediaCast.kt",
        "//client/android/compose:push_fcm/src/com/google/aetherux/push/fcm/PushFcm.kt",
        "//client/android/compose:viewfinder/src/com/google/aetherux/viewfinder/AetherViewfinderModule.kt",
        "//client/android/harness:app/src/main/AndroidManifest.xml",
        "//client/flutter/harness:oss_sources",
        "//client/flutter/tools:stage_flutter.py",
        "//client/ios/harness:Info.plist",
        "//client/ios/swiftui:cast/MediaCast.swift",
        "//client/web/runtime:canonical_types",
    ],
    main = "testing/native_view_staging_test.py",
    type_checking = True,
)

# build_app's MCP App producer bundles (dist/_aether/mcp_apps/): mcp_app_meta decoding,
# the self-contained document and manifest.json.
py_test(
    name = "mcp_app_bundle_test",
    srcs = ["testing/mcp_app_bundle_test.py"],
    data = [
        "agent_tools_codegen.py",
        "build_app.py",
        "build_common.py",
        "icon_generator.py",
        "native_view_packages.py",
    ],
    main = "testing/mcp_app_bundle_test.py",
    type_checking = True,
)

py_library(
    name = "icon_generator",
    srcs = ["icon_generator.py"],
    imports = ["."],
    type_checking = True,
)

# Fails the build if a scaffolded app's TypeScript surface can drift from
# client/web/runtime/. The data deps are load-bearing: the test walks the real
# template tree and parses the real tsconfig.json, so without them in runfiles
# every assertion would pass vacuously.
py_test(
    name = "template_hygiene_test",
    srcs = ["testing/template_hygiene_test.py"],
    data = [
        "agent_tools_codegen.py",
        "scaffolder.py",
        "//apps/aetherux/src/styles:theme.css",
        "//apps/aetherux/src/styles:theme.web.css",
        "//apps/templates/blank:template_sources",
        "//client/web/runtime:canonical_types",
        "//core:styles/aether-theme.css",
        "//core:styles/aether-theme.web.css",
        "//skills:skills_files",
    ],
    main = "testing/template_hygiene_test.py",
    type_checking = True,
)

# Fails the build if `interface AetherGlobal` falls behind the mobile runtime,
# or if the ambient `Aether` regresses to `any`. Data deps are load-bearing for
# the same reason as above: the test parses the real boa_runtime.rs and the real
# aether.d.ts, and would pass vacuously without them in runfiles.
py_test(
    name = "aether_surface_test",
    srcs = ["testing/aether_surface_test.py"],
    data = [
        "//client/web/runtime:canonical_types",
        "//core:src/boa_bootstrap_js.rs",
        "//core:src/boa_runtime.rs",
    ],
    main = "testing/aether_surface_test.py",
    type_checking = True,
)

# Bidirectional 4-platform parity ratchet (web, android, ios, flutter) for
# cross-platform `Aether.*` runtime APIs (device.showFilePicker, subscribe).
py_test(
    name = "client_plugin_parity_test",
    srcs = ["testing/client_plugin_parity_test.py"],
    data = [
        "testing/testdata/client_plugin_parity_gaps.json",
        "//client/android/compose:sdk_sources",
        "//client/flutter/sdk:oss_sources",
        "//client/ios/swiftui:oss_sources",
        "//client/web/runtime:canonical_types",
        "//client/web/runtime:runtime_sources",
        "//core:src/boa_bootstrap_js.rs",
    ],
    main = "testing/client_plugin_parity_test.py",
    type_checking = True,
)

# Fails the build if a retired script engine is referenced anywhere it can see,
# if core/src/boa_runtime.rs loses its budget/unwind invariants, or if the OSS
# entry points pick up internal paths. `bin/aether test web` runs the same file
# over a full checkout; under Bazel it walks the runfiles copy of the tree, which
# holds exactly the files below, so the data deps are load-bearing for the same
# reason as above: every file the fixed-path checks read is listed and a missing
# one fails, and the test fails if the retired-engine scan covers too few files.
# That scan reaches only what other packages export or group; packages without
# a filegroup (compilers/, client/web/ssr, ...) are covered by the checkout run.
py_test(
    name = "run_web_runtime_test",
    srcs = ["testing/run_web_runtime_test.py"],
    data = glob(
        # The scan's extensions, restricted to this package. The excludes mirror
        # the script's skip_dirs so that a locally installed
        # eslint-plugin-aether-ux/node_modules is never swept into runfiles.
        [
            "**/*.js",
            "**/*.json",
            "**/*.kt",
            "**/*.md",
            "**/*.py",
            "**/*.rs",
            "**/*.swift",
            "**/*.toml",
            "**/*.ts",
            "**/*.tsx",
        ],
        exclude = [
            "**/.cache/**",
            "**/__pycache__/**",
            "**/build/**",
            "**/dist/**",
            "**/node_modules/**",
            "**/target/**",
        ],
    ) + [
        "//:settings.gradle.kts",
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/aetherux/src/flutter:flutter_sources",
        "//apps/aetherux/src/styles:styles_files",
        "//apps/aetherux/src/swiftui:swiftui_sources",
        "//apps/templates/blank:template_sources",
        "//client/android/compose:BUILD",
        "//client/android/compose:aether_client_android_sdk_deps_query",
        "//client/android/compose:proguard-rules.pro",
        "//client/android/compose:sdk/build.gradle.kts",
        "//client/android/compose:sdk_sources",
        "//client/android/harness:BUILD",
        "//client/android/harness:app/build.gradle.kts",
        "//client/android/harness:harness_files",
        "//client/android/harness:settings.gradle.kts",
        "//client/core/android:BUILD",
        "//client/core/flutter:oss_sources",
        "//client/flutter:oss_sources",
        "//client/flutter/devtools:oss_sources",
        "//client/flutter/harness:oss_sources",
        "//client/flutter/sdk:oss_sources",
        "//client/flutter/tools:oss_sources",
        "//client/ios/harness:Package.swift",
        "//client/ios/harness:harness_files",
        "//client/ios/swiftui:aether_client_ios_sdk_deps_query",
        "//client/ios/swiftui:oss_sources",
        "//client/ios/swiftui:sdk/UpbTree.swift",
        "//client/ios/swiftui:sdk/UpbTreeControls.swift",
        "//client/web/runtime:BUILD",
        "//client/web/runtime:canonical_types",
        "//client/web/runtime:plugins.json",
        "//client/web/runtime:runtime_sources",
        "//client/web/runtime:src/aether.ts",
        "//client/web/runtime:src/color_scheme.js",
        "//client/web/runtime:src/plugins/range_patching.ts",
        "//client/web/runtime:src/plugins/state.ts",
        "//client/web/runtime:test/sink_ledger.json",
        "//client/web/runtime/plan:plan_sources",
        "//client/web/ssr:ssr_sources",
        "//compilers/compose:BUILD",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/html_passthrough_allowlist.json",
        "//core:BUILD",
        "//core:src/agent_tools.rs",
        "//core:src/agent_tools_tests.rs",
        "//core:src/ast_evaluator.rs",
        "//core:src/ast_evaluator_calls.rs",
        "//core:src/ast_evaluator_tests.rs",
        "//core:src/auth_state.rs",
        "//core:src/boa_bootstrap_js.rs",
        "//core:src/boa_host_callbacks.rs",
        "//core:src/boa_native_view.rs",
        "//core:src/boa_runtime.rs",
        "//core:src/boa_runtime_tests.rs",
        "//core:src/boa_worker.rs",
        "//core:src/c_bridge.rs",
        "//core:src/c_fast_text_and_scene.rs",
        "//core:src/c_node_tree.rs",
        "//core:src/c_node_tree_tests.rs",
        "//core:src/canvas2d.rs",
        "//core:src/canvas2d_svg.rs",
        "//core:src/canvas2d_tests.rs",
        "//core:src/computed.rs",
        "//core:src/computed_solve.rs",
        "//core:src/computed_tests.rs",
        "//common:common_sources",
        "//core:src/constants.rs",
        "//core:src/cursor_codec.rs",
        "//core:src/entity_arena.rs",
        "//core:src/entity_arena_deltas.rs",
        "//core:src/entity_arena_tests.rs",
        "//core:src/entity_wire_codec.rs",
        "//core:src/fast_text.rs",
        "//core:src/fast_text_cache.rs",
        "//core:src/fast_text_node.rs",
        "//core:src/fast_text_platform_fonts.rs",
        "//core:src/fast_text_shaper.rs",
        "//core:src/fast_text_tests.rs",
        "//core:src/flat_icon.rs",
        "//core:src/flat_ops.rs",
        "//core:src/flat_paint.rs",
        "//core:src/flat_paint_resolver.rs",
        "//core:src/flat_paint_tests.rs",
        "//core:src/flat_scene.rs",
        "//core:src/flat_scene_builder.rs",
        "//core:src/flat_scene_flattener.rs",
        "//core:src/flat_scene_tests.rs",
        "//core:src/host_events.rs",
        "//core:src/host_resolver.rs",
        "//core:src/jni_bridge.rs",
        "//core:src/jni_fast_text_and_scene.rs",
        "//core:src/jni_node_tree.rs",
        "//core:src/jni_onload.rs",
        "//core:src/jni_state_and_callbacks.rs",
        "//core:src/jni_viewport_and_cache.rs",
        "//core:src/layout_cache.rs",
        "//core:src/layout_ffi.rs",
        "//core:src/layout_ffi_tests.rs",
        "//core:src/layout_solve_cache.rs",
        "//core:src/lazy_scroll_host.rs",
        "//core:src/lib.rs",
        "//core:src/lifecycle.rs",
        "//core:src/mcp_apps.rs",
        "//core:src/mcp_apps_tests.rs",
        "//core:src/media_session.rs",
        "//core:src/node_attrs.rs",
        "//core:src/notifications_state.rs",
        "//core:src/platform_log.rs",
        "//core:src/playback.rs",
        "//core:src/plugins.rs",
        "//core:src/pre_derived_cache.rs",
        "//core:src/proto_cursor.rs",
        "//core:src/proto_schema.rs",
        "//core:src/proto_wire.rs",
        "//core:src/proto_wire_tests.rs",
        "//core:src/router_and_aot.rs",
        "//core:src/scroll_primitives.rs",
        "//core:src/server_commands.rs",
        "//core:src/shared_bundle.js",
        "//core:src/state_store.rs",
        "//core:src/state_store_eval.rs",
        "//core:src/streaming.rs",
        "//core:src/structured_state_bench.rs",
        "//core:src/tests.rs",
        "//core:src/tests/canvas_tests.rs",
        "//core:src/tests/class_binding_tests.rs",
        "//core:src/tests/command_tests.rs",
        "//core:src/tests/derived_layout_tests.rs",
        "//core:src/tests/parsing_tests.rs",
        "//core:src/tests/reactive_state_tests.rs",
        "//core:src/tests/repeater_tests.rs",
        "//core:src/tests/storage_and_scripting_tests.rs",
        "//core:src/text_metrics.rs",
        "//core:src/token_native_assets.rs",
        "//core:src/token_resolver.rs",
        "//core:src/token_resolver_tests.rs",
        "//core:src/transitions.rs",
        "//core:src/upb_node_tree.rs",
        "//core:src/upb_node_tree_edits.rs",
        "//core:src/upb_node_tree_flat.rs",
        "//core:src/upb_node_tree_inherit.rs",
        "//core:src/upb_node_tree_pack.rs",
        "//core:src/upb_node_tree_tests.rs",
        "//core:src/upb_node_tree_tests/arena_tests.rs",
        "//core:src/upb_node_tree_tests/edit_tests.rs",
        "//core:src/upb_node_tree_tests/flat_coverage.rs",
        "//core:src/upb_node_tree_tests/flat_mode_tests.rs",
        "//core:src/upb_node_tree_tests/inherit_tests.rs",
        "//core:src/upb_node_tree_tests/reconcile_tests.rs",
        "//core:src/upb_node_tree_tests/render_flag_tests.rs",
        "//core:src/upb_node_tree_tests/style_phase_tests.rs",
        "//core:src/upb_node_tree_tests/text_tests.rs",
        "//core:src/upb_node_tree_tests/topology_tests.rs",
        "//core:src/upb_parser.rs",
        "//core:src/upb_parser_tests.rs",
        "//core:src/upb_repeater_compiled.rs",
        "//core:src/upb_repeater_diff.rs",
        "//core:src/upb_tree_patches.rs",
        "//core:src/viewport_state.rs",
        "//core:src/viewport_updates.rs",
        "//core:src/visibility.rs",
        "//core:styles",
        "//evals:oss_sources",
        "//native_views:packages",
        "//protocol:BUILD",
        "//server:compiler_helper",
        "//tools/eslint-plugin-aether-ux/src:index.ts",
        "//tools/eslint-plugin-aether-ux/src/rules:no-untranslated-a11y-attrs.ts",
        "//tools/eslint-plugin-aether-ux/src/rules:prefer-format-number.ts",
    ],
    main = "testing/run_web_runtime_test.py",
    type_checking = True,
)

py_library(
    name = "build_common",
    srcs = ["build_common.py"],
    imports = ["."],
    type_checking = True,
)

py_library(
    name = "image_optimizer",
    srcs = ["image_optimizer.py"],
    imports = ["."],
    type_checking = True,
)

# Agent tools (`useTool`): the dist/_aether/agent_tools.json manifest build_app writes and the
# AppFunctions / App Intents / Dart sources the app scaffolders render from it.
py_library(
    name = "agent_tools_codegen",
    srcs = ["agent_tools_codegen.py"],
    imports = ["."],
    type_checking = True,
)

py_binary(
    name = "agent_tools_codegen_bin",
    srcs = ["agent_tools_codegen.py"],
    main = "agent_tools_codegen.py",
    type_checking = True,
)

py_test(
    name = "agent_tools_codegen_test",
    srcs = ["testing/agent_tools_codegen_test.py"],
    data = ["agent_tools_codegen.py"],
    main = "testing/agent_tools_codegen_test.py",
    type_checking = True,
)

py_library(
    name = "build_app",
    srcs = ["build_app.py"],
    data = [
        "//client/flutter/tools:stage_flutter.py",
    ],
    imports = ["."],
    type_checking = True,
    deps = [
        ":agent_tools_codegen",
        ":build_common",
        ":icon_generator",
        ":image_optimizer",
        ":native_view_packages",
    ],
)

py_binary(
    name = "build_app_bin",
    srcs = ["build_app.py"],
    main = "build_app.py",
    type_checking = True,
    deps = [
        ":agent_tools_codegen",
        ":build_app",
        ":build_common",
        ":icon_generator",
        ":image_optimizer",
        ":native_view_packages",
    ],
)

py_library(
    name = "build_platform",
    srcs = ["build_platform.py"],
    imports = ["."],
    type_checking = True,
    deps = [":build_common"],
)

py_library(
    name = "doctor",
    srcs = ["doctor.py"],
    type_checking = True,
)

rust_binary(
    name = "aether_bundler",
    srcs = [
        "src/bundler.rs",
        "src/bundler_cli.rs",
        "src/bundler_compile.rs",
        "src/bundler_config.rs",
        "src/bundler_icons.rs",
        "src/bundler_output.rs",
        "src/bundler_routes.rs",
        "src/bundler_runtime.rs",
        "src/bundler_tests.rs",
        "src/bundler_tokens.rs",
    ],
    compile_data = [
        "//client/web/runtime:inlined_assets",
        "//protocol:dictionary_files",
    ],
    crate_features = ["bazel"],
    crate_root = "src/bundler.rs",
    data = [
        "//client/web/runtime:inlined_assets",
        "//core:hermetic_test_fonts",
        "//protocol:dictionary_files",
    ],
    edition = "2021",
    deps = [
        ":aether_render_lib",
        "//client/web/runtime:aether_web_assets",
        "//client/web/runtime/plan:aether_runtime_plan",
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/a2ui:aether_a2ui_compiler",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/md:aether_md_compiler",
        "//compilers/styles:aether_styles",
        "//compilers/swiftui:aether_swift_compiler",
        "//deps/rust:pulldown-cmark",
        "//deps/rust:rayon",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/wire:aether_wire",
        "//server/studio:aether_studio_assets",
    ],
)

rust_test(
    name = "aether_bundler_test",
    crate = ":aether_bundler",
    crate_features = ["bazel"],
    data = ["//core:hermetic_test_fonts"],
)

rust_binary(
    name = "aether_bench",
    srcs = ["src/bench.rs"],
    edition = "2021",
    env = {
        "AETHER_DOCS_DIR": project_path("apps/aetherux/src/docs"),
    },
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//compilers/md:aether_md_compiler",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

exports_files(
    [
        "agent_tools_codegen.py",
        "gen_node_accessors.py",
        "native_view_packages.py",
        "testing/testdata/expression_test_cases.json",
        # Generated; regenerate via the ssr:aether_web_ssr_test golden test.
        "testing/testdata/expression_manifest_golden.js",
        # Shared by ssr/src/route.rs and the web runtime's route_policy_spec.
        "testing/testdata/route_trust_vectors.json",
        # Shared by common/src/attributed.rs and the web runtime's attributed_spec.
        "testing/testdata/attributed_run_vectors.json",
        # Shared by common/src/route_url.rs and the web runtime's route_url_spec.
        "testing/testdata/route_url_vectors.json",
    ],
    visibility = ["//visibility:public"],
)

# Generates the zero-copy UINode accessor surface from layout.proto. The script
# is plain open-source Python; this target is only the Bazel entry point for it,
# and the open-source build invokes the same script from the Makefile.
py_binary(
    name = "gen_node_accessors",
    srcs = ["gen_node_accessors.py"],
    type_checking = True,
)

py_binary(
    name = "gen_upb_kotlin_proto",
    srcs = ["gen_upb_kotlin_proto.py"],
    type_checking = True,
)

rust_binary(
    name = "aether_i18n",
    srcs = ["src/i18n_cli.rs"],
    edition = "2021",
    deps = [
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/md:aether_md_compiler",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_i18n_test",
    crate = ":aether_i18n",
)

# `aether i18n lint --strict` over the reference app's catalogs (i18n P0).
py_test(
    name = "aetherux_i18n_lint_test",
    srcs = ["testing/aetherux_i18n_lint_test.py"],
    data = [
        ":aether_i18n",
        "//apps/aetherux:corpus_sources",
        "//apps/aetherux:locales",
    ],
    type_checking = True,
)

rust_library(
    name = "aether_mock_inspect",
    srcs = glob(
        ["mock_inspect/src/**/*.rs"],
        exclude = ["mock_inspect/src/main.rs"],
    ),
    crate_root = "mock_inspect/src/lib.rs",
    edition = "2021",
    deps = [
        "//deps/rust:image",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_mock_inspect_test",
    crate = ":aether_mock_inspect",
)

rust_test(
    name = "aether_mock_inspect_synthetic_test",
    size = "medium",
    srcs = ["mock_inspect/tests/synthetic_test.rs"],
    data = [
        ":aether_render",
        "//core:hermetic_test_fonts",
    ],
    edition = "2021",
    deps = [
        ":aether_mock_inspect",
        "//deps/rust:image",
        "//deps/rust:serde_json",
    ],
)

# `aether fit`: tunes a component's numeric style literals against goldens
# (`fit/src/lib.rs`), shared by the eval harness and the `aether_fit` CLI.
rust_library(
    name = "aether_fit",
    srcs = [
        "fit/src/lib.rs",
        "fit/src/native.rs",
        "fit/src/params.rs",
        "fit/src/pixel.rs",
        "fit/src/presets.rs",
    ],
    crate_root = "fit/src/lib.rs",
    edition = "2021",
    deps = [
        "//compilers/compose:aether_compose_compiler",
        "//deps/rust:image",
        "//deps/rust:oxc_allocator",
        "//deps/rust:oxc_ast",
        "//deps/rust:oxc_ast_visit",
        "//deps/rust:oxc_parser",
        "//deps/rust:oxc_span",
        "//deps/rust:oxc_syntax",
    ],
)

rust_test(
    name = "aether_fit_test",
    crate = ":aether_fit",
)

# `aether fit` CLI: fits a component against design mocks; `--watch` refits on save.
rust_binary(
    name = "aether_fit_cli",
    srcs = ["fit/src/main.rs"],
    data = ["//core:hermetic_test_fonts"],
    edition = "2021",
    deps = [
        ":aether_fit",
        ":aether_fix",
        ":aether_render_lib",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//deps/rust:image",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_fit_cli_test",
    crate = ":aether_fit_cli",
)

# `aether fix` multi-dialect library, shared by `aether_fix_cli` and `aether_render` (`mcp`).
rust_library(
    name = "aether_fix",
    srcs = [
        "fix/src/dialects.rs",
        "fix/src/lib.rs",
        "fix/src/standalone.rs",
    ],
    crate_root = "fix/src/lib.rs",
    edition = "2021",
    deps = [
        "//common:aether_common",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
    ],
)

rust_test(
    name = "aether_fix_test",
    crate = ":aether_fix",
)

# `aether fix`: applies the machine-applicable edits the compiler's findings
# carry (`aether_compiler::fix`) and recompiles.
rust_binary(
    name = "aether_fix_cli",
    srcs = [
        "fix/src/main.rs",
    ],
    crate_root = "fix/src/main.rs",
    edition = "2021",
    deps = [
        ":aether_fix",
        "//common:aether_common",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/jsx:aether_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//deps/rust:serde_json",
    ],
)

rust_test(
    name = "aether_fix_cli_test",
    crate = ":aether_fix_cli",
)

rust_binary(
    name = "aether_inspect",
    srcs = ["mock_inspect/src/main.rs"],
    edition = "2021",
    deps = [
        ":aether_mock_inspect",
        ":aether_render_lib",
        "//deps/rust:serde_json",
    ],
)

# Renders compiled screens and writes what they draw as JSON, for the cross-dialect rendered
# parity check (`compilers/tests/ui_parity.py`).
rust_binary(
    name = "aether_render_primitives",
    srcs = ["src/render_primitives_cli.rs"],
    crate_root = "src/render_primitives_cli.rs",
    edition = "2021",
    deps = [
        ":aether_render_lib",
        "//client/web/ssr:aether_web_ssr",
        "//deps/rust:serde_json",
        "//protocol:protobuf",
    ],
)

rust_library(
    name = "aether_render_lib",
    srcs = [
        "src/render_audit.rs",
        "src/render_golden.rs",
        "src/render_icons.rs",
        "src/render_lib.rs",
        "src/render_primitives.rs",
        "src/render_scene.rs",
        "src/render_svg.rs",
    ],
    compile_data = [
        "//core:src/shared_bundle.js",
        "//core:styles/tokens.json",
    ],
    crate_root = "src/render_lib.rs",
    data = ["//core:hermetic_test_fonts"],
    edition = "2021",
    deps = [
        ":aether_mock_inspect",
        "//client/core/ios:aether_client_core_shared",
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/styles:aether_styles",
        "//core/layout_solver:aether_layout_solver",
        "//deps/rust:base64_v0_22",
        "//deps/rust:image",
        "//deps/rust:rustybuzz",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:tiny-skia",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_binary(
    name = "aether_render",
    srcs = [
        "fit/src/main.rs",
        "fix/src/main.rs",
        "mock_inspect/src/main.rs",
        "src/i18n_cli.rs",
        "src/install_cli.rs",
        "src/mcp.rs",
        "src/render_cli.rs",
        "src/script_host_cli.rs",
    ],
    compile_data = [
        "//:llms.txt",
        "//skills:skills_files",
    ],
    crate_features = ["mcp_embedded"],
    crate_root = "src/render_cli.rs",
    data = ["//core:hermetic_test_fonts"],
    edition = "2021",
    deps = [
        ":aether_fit",
        ":aether_fix",
        ":aether_mock_inspect",
        ":aether_render_lib",
        "//client/core/ios:aether_client_core_shared",
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/a2ui:aether_a2ui_compiler",
        "//compilers/compose:aether_compose_compiler",
        "//compilers/flutter:aether_flutter_compiler",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/jsx:aether_compiler",
        "//compilers/md:aether_md_compiler",
        "//compilers/swiftui:aether_swift_compiler",
        "//deps/rust:base64_v0_22",
        "//deps/rust:image",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:sha2",
        "//deps/rust:tiny-skia",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

rust_test(
    name = "aether_render_lib_test",
    crate = ":aether_render_lib",
    data = ["//core:hermetic_test_fonts"],
    # The `scroll` step test compiles its screen.
    deps = ["//compilers/jsx:aether_compiler"],
)

rust_test(
    name = "aether_render_test",
    crate = ":aether_render",
    crate_features = ["mcp_embedded"],
    data = ["//core:hermetic_test_fonts"],
)

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob(
        [
            "**/*.bzl",
            "**/*.py",
            "**/*.rs",
            "**/*.sh",
            "**/*.ts",
        ],
        exclude = [
            "**/node_modules/**",
            "**/target/**",
        ],
    ),
)

# The tools' sources, for the open-source compliance test (//oss).
filegroup(
    name = "oss_test_sources",
    srcs = ["BUILD"] + glob(
        [
            "**/*.js",
            "**/*.json",
            "**/*.kt",
            "**/*.md",
            "**/*.py",
            "**/*.rs",
            "**/*.swift",
            "**/*.toml",
            "**/*.ts",
            "**/*.tsx",
        ],
        exclude = [
            "**/.cache/**",
            "**/__pycache__/**",
            "**/build/**",
            "**/dist/**",
            "**/node_modules/**",
            "**/target/**",
        ],
    ),
    visibility = ["//oss:__pkg__"],
)
