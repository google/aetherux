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

# client/web/ssr/BUILD
# Bazel build target specification for AetherUX Web Server-Side Rendering (SSR) Engine

load("//build_defs:config.bzl", "project_path")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["src/html/catalog_icon_paths.rs"])

rust_library(
    name = "aether_build_version",
    srcs = [":src/build_version.rs"],
    edition = "2021",
)

# Reusable Core Serialization Library target
rust_library(
    name = "aether_web_ssr",
    srcs = [
        "src/atomic.rs",
        "src/base62.rs",
        "src/build_version.rs",
        "src/constants.rs",
        "src/csp.rs",
        "src/css.rs",
        "src/css_animation.rs",
        "src/css_atomic_registry.rs",
        "src/css_bundle.rs",
        "src/css_layer.rs",
        "src/css_selectors.rs",
        "src/css_tests.rs",
        "src/diagnostic.rs",
        "src/dictionary.rs",
        "src/expr.rs",
        "src/expr_actions.rs",
        "src/expr_bindings.rs",
        "src/expr_compiled.rs",
        "src/expr_derived.rs",
        "src/expr_js.rs",
        "src/expr_tests.rs",
        "src/html.rs",
        "src/html/actions.rs",
        "src/html/agent_tools.rs",
        "src/html/attrs.rs",
        "src/html/catalog_icon_paths.rs",
        "src/html/commands.rs",
        "src/html/entry.rs",
        "src/html/gestures.rs",
        "src/html/icon.rs",
        "src/html/lfh.rs",
        "src/html/loops.rs",
        "src/html/manifest_js.rs",
        "src/html/mcp_apps.rs",
        "src/html/node_style.rs",
        "src/html/prepass.rs",
        "src/html/proto_util.rs",
        "src/html/repeater_probe.rs",
        "src/html/route_scripts.rs",
        "src/html/row_template.rs",
        "src/html/scroll_timeline.rs",
        "src/html/svg.rs",
        "src/html/tags.rs",
        "src/html/text_attributed.rs",
        "src/html/text_rich.rs",
        "src/html/text_runs.rs",
        "src/html/transitions.rs",
        "src/html/values.rs",
        "src/html/visitor.rs",
        "src/html/visitor/components.rs",
        "src/html/visitor/components/controls.rs",
        "src/html/visitor/components/embed.rs",
        "src/html/visitor/components/image.rs",
        "src/html/visitor/components/input.rs",
        "src/html/visitor/components/layout.rs",
        "src/html/visitor/components/media.rs",
        "src/html/visitor/components/misc.rs",
        "src/html/visitor/components/overlay.rs",
        "src/html/visitor/components/routing.rs",
        "src/html/visitor/components/svg.rs",
        "src/html/visitor/components/text.rs",
        "src/html/visitor/containers.rs",
        "src/html/visitor/frame.rs",
        "src/html/visitor/harvest.rs",
        "src/html/visitor/helpers.rs",
        "src/html/visitor/repeater.rs",
        "src/image_metadata.rs",
        "src/js.rs",
        "src/lazy_scroll.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
        "src/manifest_lift.rs",
        "src/native_views.rs",
        "src/route.rs",
        "src/url_base.rs",
        "src/web.rs",
        "src/web_artifacts.rs",
        "src/web_chunks.rs",
        "src/web_head.rs",
        "src/web_tests.rs",
    ],
    compile_data = [
        "//client/web/runtime:compile_preview_runtime",
        "//client/web/runtime:src/reset.css",
        "//client/web/runtime:src/aether-base.web.css",
        "//client/web/runtime:src/aether-components.web.css",
        "//client/web/runtime:src/aether-docs.web.css",
        "//client/web/runtime:src/aether-docs-theme.web.css",
        "//client/web/runtime:compile_color_scheme_script",
        "//client/web/runtime:compile_media_query_script",
        "//core:styles/aether-base.css",
        "//core:styles/aether-components.css",
        "//core:styles/aether-docs.css",
        "//core:styles/aether-docs-theme.css",
        "//core:styles/tokens.json",
        "//client/web/runtime:src/aether-camera.css",
        "//client/web/runtime:src/aether-lightbox.css",
        "//client/web/runtime:inlined_assets",
    ],
    edition = "2021",
    rustc_env = {
        "AETHER_JS_PATH": "$(execpath //client/web/runtime:compile_preview_runtime)",
        "AETHER_RESET_CSS_PATH": "$(execpath //client/web/runtime:src/reset.css)",
        "AETHER_BASE_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-base.web.css)",
        "AETHER_COMPONENTS_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-components.web.css)",
        "AETHER_DOCS_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-docs.web.css)",
        "AETHER_DOCS_THEME_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-docs-theme.web.css)",
        "AETHER_COLOR_SCHEME_JS_PATH": "$(execpath //client/web/runtime:compile_color_scheme_script)",
        "AETHER_MEDIA_QUERY_JS_PATH": "$(execpath //client/web/runtime:compile_media_query_script)",
        "AETHER_BASE_CSS_PATH": "$(execpath //core:styles/aether-base.css)",
        "AETHER_COMPONENTS_CSS_PATH": "$(execpath //core:styles/aether-components.css)",
        "AETHER_DOCS_CSS_PATH": "$(execpath //core:styles/aether-docs.css)",
        "AETHER_DOCS_THEME_CSS_PATH": "$(execpath //core:styles/aether-docs-theme.css)",
        "AETHER_TOKENS_JSON_PATH": "$(execpath //core:styles/tokens.json)",
        "AETHER_CAMERA_CSS_PATH": "$(execpath //client/web/runtime:src/aether-camera.css)",
        "AETHER_LIGHTBOX_CSS_PATH": "$(execpath //client/web/runtime:src/aether-lightbox.css)",
    },
    deps = [
        ":aether_build_version",
        "//client/web/runtime/plan:aether_runtime_plan",
        "//common:aether_common",
        "//compilers/styles:aether_styles",
        "//core/lazy_scroll:aether_lazy_scroll",
        "//core/render_flags:aether_render_flags",
        "//deps/proto:upb_rust_sys",
        "//deps/rust:lazy_static",
        "//deps/rust:pulldown-cmark_v0_9",
        "//deps/rust:regex",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_lfh",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/style_kv:aether_style_kv",
        "//protocol/wire:aether_wire",
    ],
)

# Dynamic Native Executable compilation target
rust_binary(
    name = "aether_web_ssr_cli",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [
        ":aether_web_ssr",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
    ],
)

# Standard Dynamic Unit & Integration Testing target
rust_test(
    name = "aether_web_ssr_test",
    srcs = [
        "src/atomic.rs",
        "src/base62.rs",
        "src/build_version.rs",
        "src/constants.rs",
        "src/csp.rs",
        "src/css.rs",
        "src/css_animation.rs",
        "src/css_atomic_registry.rs",
        "src/css_bundle.rs",
        "src/css_layer.rs",
        "src/css_selectors.rs",
        "src/css_tests.rs",
        "src/diagnostic.rs",
        "src/dictionary.rs",
        "src/expr.rs",
        "src/expr_actions.rs",
        "src/expr_bindings.rs",
        "src/expr_compiled.rs",
        "src/expr_derived.rs",
        "src/expr_js.rs",
        "src/expr_tests.rs",
        "src/html.rs",
        "src/html/actions.rs",
        "src/html/agent_tools.rs",
        "src/html/attrs.rs",
        "src/html/catalog_icon_paths.rs",
        "src/html/commands.rs",
        "src/html/entry.rs",
        "src/html/gestures.rs",
        "src/html/icon.rs",
        "src/html/lfh.rs",
        "src/html/loops.rs",
        "src/html/manifest_js.rs",
        "src/html/mcp_apps.rs",
        "src/html/node_style.rs",
        "src/html/prepass.rs",
        "src/html/proto_util.rs",
        "src/html/repeater_probe.rs",
        "src/html/route_scripts.rs",
        "src/html/row_template.rs",
        "src/html/scroll_timeline.rs",
        "src/html/svg.rs",
        "src/html/tags.rs",
        "src/html/tests.rs",
        "src/html/tests/actions.rs",
        "src/html/tests/agent_tools.rs",
        "src/html/tests/attributed.rs",
        "src/html/tests/commands.rs",
        "src/html/tests/elements.rs",
        "src/html/tests/i18n.rs",
        "src/html/tests/manifest_js.rs",
        "src/html/tests/mcp_apps.rs",
        "src/html/tests/native_views.rs",
        "src/html/tests/parity.rs",
        "src/html/tests/route_scripts.rs",
        "src/html/tests/row_templates.rs",
        "src/html/tests/security.rs",
        "src/html/tests/svg_canvas.rs",
        "src/html/tests/text_runs.rs",
        "src/html/tests/transitions.rs",
        "src/html/text_attributed.rs",
        "src/html/text_rich.rs",
        "src/html/text_runs.rs",
        "src/html/transitions.rs",
        "src/html/values.rs",
        "src/html/visitor.rs",
        "src/html/visitor/components.rs",
        "src/html/visitor/components/controls.rs",
        "src/html/visitor/components/embed.rs",
        "src/html/visitor/components/image.rs",
        "src/html/visitor/components/input.rs",
        "src/html/visitor/components/layout.rs",
        "src/html/visitor/components/media.rs",
        "src/html/visitor/components/misc.rs",
        "src/html/visitor/components/overlay.rs",
        "src/html/visitor/components/routing.rs",
        "src/html/visitor/components/svg.rs",
        "src/html/visitor/components/text.rs",
        "src/html/visitor/containers.rs",
        "src/html/visitor/frame.rs",
        "src/html/visitor/harvest.rs",
        "src/html/visitor/helpers.rs",
        "src/html/visitor/repeater.rs",
        "src/image_metadata.rs",
        "src/js.rs",
        "src/lazy_scroll.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
        "src/manifest_lift.rs",
        "src/native_views.rs",
        "src/route.rs",
        "src/url_base.rs",
        "src/web.rs",
        "src/web_artifacts.rs",
        "src/web_chunks.rs",
        "src/web_head.rs",
        "src/web_tests.rs",
    ],
    compile_data = [
        # Scanned (not compiled) by the string-dispatch guard in src/html/tests.rs.
        "src/main.rs",
        "//client/web/runtime:compile_preview_runtime",
        "//client/web/runtime:src/reset.css",
        "//client/web/runtime:src/aether-base.web.css",
        "//client/web/runtime:src/aether-components.web.css",
        "//client/web/runtime:src/aether-docs.web.css",
        "//client/web/runtime:src/aether-docs-theme.web.css",
        "//client/web/runtime:compile_color_scheme_script",
        "//client/web/runtime:compile_media_query_script",
        "//core:styles/aether-base.css",
        "//core:styles/aether-components.css",
        "//core:styles/aether-docs.css",
        "//core:styles/aether-docs-theme.css",
        "//core:styles/tokens.json",
        "//client/web/runtime:src/aether-camera.css",
        "//client/web/runtime:src/aether-lightbox.css",
        "//client/web/runtime:inlined_assets",
        "//client/web/runtime:src/http_errors.ts",
    ],
    # Runtime (not compile-time) inputs for the shared-vector tests in html.rs
    # and route.rs.
    data = [
        "//tools:testing/testdata/attributed_run_vectors.json",
        "//tools:testing/testdata/expression_manifest_golden.js",
        "//tools:testing/testdata/expression_test_cases.json",
        "//tools:testing/testdata/route_trust_vectors.json",
    ],
    edition = "2021",
    rustc_env = {
        "AETHER_JS_PATH": "$(execpath //client/web/runtime:compile_preview_runtime)",
        "AETHER_RESET_CSS_PATH": "$(execpath //client/web/runtime:src/reset.css)",
        "AETHER_BASE_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-base.web.css)",
        "AETHER_COMPONENTS_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-components.web.css)",
        "AETHER_DOCS_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-docs.web.css)",
        "AETHER_DOCS_THEME_WEB_CSS_PATH": "$(execpath //client/web/runtime:src/aether-docs-theme.web.css)",
        "AETHER_COLOR_SCHEME_JS_PATH": "$(execpath //client/web/runtime:compile_color_scheme_script)",
        "AETHER_MEDIA_QUERY_JS_PATH": "$(execpath //client/web/runtime:compile_media_query_script)",
        "AETHER_BASE_CSS_PATH": "$(execpath //core:styles/aether-base.css)",
        "AETHER_COMPONENTS_CSS_PATH": "$(execpath //core:styles/aether-components.css)",
        "AETHER_DOCS_CSS_PATH": "$(execpath //core:styles/aether-docs.css)",
        "AETHER_DOCS_THEME_CSS_PATH": "$(execpath //core:styles/aether-docs-theme.css)",
        "AETHER_TOKENS_JSON_PATH": "$(execpath //core:styles/tokens.json)",
        "AETHER_CAMERA_CSS_PATH": "$(execpath //client/web/runtime:src/aether-camera.css)",
        "AETHER_LIGHTBOX_CSS_PATH": "$(execpath //client/web/runtime:src/aether-lightbox.css)",
        "AETHER_HTTP_ERRORS_TS_PATH": "$(execpath //client/web/runtime:src/http_errors.ts)",
    },
    deps = [
        ":aether_build_version",
        "//client/web/runtime/plan:aether_runtime_plan",
        "//common:aether_common",
        "//compilers/styles:aether_styles",
        "//core/lazy_scroll:aether_lazy_scroll",
        "//core/render_flags:aether_render_flags",
        "//deps/proto:upb_rust_sys",
        "//deps/rust:lazy_static",
        "//deps/rust:pulldown-cmark_v0_9",
        "//deps/rust:regex",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_lfh",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/style_kv:aether_style_kv",
        "//protocol/wire:aether_wire",
    ],
)

# The SSR's own goldens: the page and layout JSON per compiled route, the
# size ledger and the script inline strategies. See tests/ssr_golden_test.rs.
filegroup(
    name = "ssr_goldens",
    srcs = glob(
        ["testdata/golden/**"],
        allow_empty = True,
    ),
)

filegroup(
    name = "ssr_sources",
    srcs = [
        "BUILD",
        "README.md",
    ] + glob([
        "src/**/*.rs",
        "tests/**/*.rs",
    ]),
)

# Golden coverage of the SSR output over the compiler's route goldens
# (`//compilers/jsx:route_goldens`), so
# a change to what this crate emits is visible file by file. Its own binary:
# it renders every route, and a mismatch there should not hide a unit failure
# (or the reverse).
rust_test(
    name = "aether_web_ssr_golden_test",
    srcs = ["tests/ssr_golden_test.rs"],
    crate_root = "tests/ssr_golden_test.rs",
    data = [
        ":ssr_goldens",
        # Trust per route comes from each application's sandbox.trusted_routes.
        "//apps/aetherux:aether_app_config.json",
        # Catalogs for the i18n showcase's per-locale goldens.
        "//apps/aetherux:locales",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
    ],
    edition = "2021",
    env = {
        "AETHER_APPS_DIR": project_path("apps"),
        "AETHER_ROUTE_GOLDEN_DIR": project_path("compilers/jsx/testdata/golden"),
        "AETHER_SSR_GOLDEN_DIR": package_name() + "/testdata/golden",
    },
    deps = [
        ":aether_web_ssr",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//deps/rust:serde_json",
        "//protocol:aether_literal_json",
        "//protocol:protobuf",
    ],
)

genrule(
    name = "generate_build_version",
    # Every source of the renderer (the generated file itself excluded): the
    # value salts layout ETags, so any renderer change must change it.
    srcs = [
        "//common:common_sources",
        "//protocol:layout.proto",
        "src/atomic.rs",
        "src/base62.rs",
        "src/constants.rs",
        "src/csp.rs",
        "src/css.rs",
        "src/css_animation.rs",
        "src/css_atomic_registry.rs",
        "src/css_bundle.rs",
        "src/css_layer.rs",
        "src/css_selectors.rs",
        "src/css_tests.rs",
        "src/diagnostic.rs",
        "src/dictionary.rs",
        "src/expr.rs",
        "src/expr_actions.rs",
        "src/expr_bindings.rs",
        "src/expr_compiled.rs",
        "src/expr_derived.rs",
        "src/expr_js.rs",
        "src/expr_tests.rs",
        "src/html.rs",
        "src/html/actions.rs",
        "src/html/attrs.rs",
        "src/html/commands.rs",
        "src/html/entry.rs",
        "src/html/gestures.rs",
        "src/html/catalog_icon_paths.rs",
        "src/html/icon.rs",
        "src/html/lfh.rs",
        "src/html/loops.rs",
        "src/html/manifest_js.rs",
        "src/html/agent_tools.rs",
        "src/html/mcp_apps.rs",
        "src/html/node_style.rs",
        "src/html/prepass.rs",
        "src/html/proto_util.rs",
        "src/html/repeater_probe.rs",
        "src/html/route_scripts.rs",
        "src/html/row_template.rs",
        "src/html/scroll_timeline.rs",
        "src/html/svg.rs",
        "src/html/tags.rs",
        "src/html/text_attributed.rs",
        "src/html/text_rich.rs",
        "src/html/text_runs.rs",
        "src/html/transitions.rs",
        "src/html/values.rs",
        "src/html/visitor.rs",
        "src/html/visitor/components.rs",
        "src/html/visitor/components/controls.rs",
        "src/html/visitor/components/embed.rs",
        "src/html/visitor/components/image.rs",
        "src/html/visitor/components/input.rs",
        "src/html/visitor/components/layout.rs",
        "src/html/visitor/components/media.rs",
        "src/html/visitor/components/misc.rs",
        "src/html/visitor/components/overlay.rs",
        "src/html/visitor/components/routing.rs",
        "src/html/visitor/components/svg.rs",
        "src/html/visitor/components/text.rs",
        "src/html/visitor/containers.rs",
        "src/html/visitor/frame.rs",
        "src/html/visitor/harvest.rs",
        "src/html/visitor/helpers.rs",
        "src/html/visitor/repeater.rs",
        "src/image_metadata.rs",
        "src/js.rs",
        "src/lazy_scroll.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
        "src/manifest_lift.rs",
        "src/native_views.rs",
        "src/route.rs",
        "src/url_base.rs",
        "src/web.rs",
        "src/web_artifacts.rs",
        "src/web_chunks.rs",
        "src/web_head.rs",
        "src/web_tests.rs",
    ],
    outs = ["src/build_version.rs"],
    cmd = """
    # Sort sources alphabetically to ensure stable cat order
    SORTED_SRCS=$$(echo $(SRCS) | tr ' ' '\\n' | sort)
    # md5sum on Linux, /sbin/md5 on macOS (outside the action PATH): the same digest.
    if command -v md5sum >/dev/null; then MD5=md5sum; else MD5='/sbin/md5 -r'; fi
    HASH=$$(cat $$SORTED_SRCS | $$MD5 | cut -d' ' -f1)
    cat << 'EOF' > $@
// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// Auto-generated. Do not edit.
EOF
    echo 'pub const WORKSPACE_BUILD_ID: &str = "'$$HASH'";' >> $@
    echo 'pub const DEV_MAGIC_MARKER: [u8; 4] = [0xAE, 0x0B, 0x1D, 0x1D];' >> $@
    """,
)
