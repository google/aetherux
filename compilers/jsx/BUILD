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
load("//build_defs:python.bzl", "py_binary", "py_test")
load("//build_defs:rust.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# The crate directory relative to the workspace root, for tests/support/mod.rs
# to find the checked-in data under runfiles.
CRATE_DIR_ENV = {"AETHER_JSX_CRATE_DIR": package_name()}

# What every test that includes tests/support/mod.rs needs.
TEST_SUPPORT_DEPS = [
    ":aether_compiler",
    "//protocol:layout_rust_proto",
    "//protocol:expr_rust_proto",
    "//protocol:protobuf",
    "//protocol/style_kv:aether_style_kv",
    "//deps/rust:oxc_allocator",
    "//deps/rust:oxc_parser",
    "//deps/rust:oxc_semantic",
    "//deps/rust:oxc_span",
    "//deps/rust:serde_json",
]

rust_library(
    name = "aether_compiler",
    srcs = [
        "src/driver.rs",
        "src/expr.rs",
        "src/expr/const_fold.rs",
        "src/expr/frames.rs",
        "src/expr/lower.rs",
        "src/expr/lower/calls.rs",
        "src/expr/lower/desugar.rs",
        "src/expr/lower/format_locale.rs",
        "src/expr/lower/helpers.rs",
        "src/expr/lower/hygiene.rs",
        "src/expr/lower/media.rs",
        "src/expr/lower/members.rs",
        "src/expr/lower/regex.rs",
        "src/expr/lower/viewport.rs",
        "src/expr/vocab.rs",
        "src/ffi.rs",
        "src/fix.rs",
        "src/lib.rs",
        "src/limits.rs",
        "src/lower.rs",
        "src/lower/actions.rs",
        "src/lower/agents.rs",
        "src/lower/attr_table.rs",
        "src/lower/attrs.rs",
        "src/lower/blocks.rs",
        "src/lower/body_loops.rs",
        "src/lower/builtins.rs",
        "src/lower/class_names.rs",
        "src/lower/collapsing_header.rs",
        "src/lower/command_args.rs",
        "src/lower/command_table.rs",
        "src/lower/commands.rs",
        "src/lower/components.rs",
        "src/lower/continuations.rs",
        "src/lower/custom_hooks.rs",
        "src/lower/derived_cel.rs",
        "src/lower/dialog.rs",
        "src/lower/element.rs",
        "src/lower/endpoints.rs",
        "src/lower/entities.rs",
        "src/lower/fetch_errors.rs",
        "src/lower/graphics.rs",
        "src/lower/hooks.rs",
        "src/lower/i18n.rs",
        "src/lower/jsx_lookup.rs",
        "src/lower/lifecycle.rs",
        "src/lower/loops.rs",
        "src/lower/media.rs",
        "src/lower/modules.rs",
        "src/lower/mount.rs",
        "src/lower/native_view_aot.rs",
        "src/lower/package_modules.rs",
        "src/lower/picture.rs",
        "src/lower/props.rs",
        "src/lower/repeater.rs",
        "src/lower/repeater/callback.rs",
        "src/lower/repeater/filter.rs",
        "src/lower/repeater/unroll.rs",
        "src/lower/script.rs",
        "src/lower/script/emit.rs",
        "src/lower/script/fold.rs",
        "src/lower/script/host_functions.rs",
        "src/lower/script/shapes.rs",
        "src/lower/script/standalone.rs",
        "src/lower/scroll_link.rs",
        "src/lower/scroll_transition.rs",
        "src/lower/snapshot.rs",
        "src/lower/static_eval.rs",
        "src/lower/styled_runs.rs",
        "src/lower/styles.rs",
        "src/lower/symbols.rs",
        "src/lower/tabs.rs",
        "src/lower/test_support.rs",
        "src/lower/tests.rs",
        "src/lower/tests/agents.rs",
        "src/lower/tests/attrs.rs",
        "src/lower/tests/builtins.rs",
        "src/lower/tests/camera.rs",
        "src/lower/tests/commands.rs",
        "src/lower/tests/conditional.rs",
        "src/lower/tests/const_fold.rs",
        "src/lower/tests/desugar.rs",
        "src/lower/tests/diagnostics.rs",
        "src/lower/tests/element.rs",
        "src/lower/tests/endpoints.rs",
        "src/lower/tests/expr.rs",
        "src/lower/tests/gestures.rs",
        "src/lower/tests/graphics.rs",
        "src/lower/tests/handlers.rs",
        "src/lower/tests/hooks.rs",
        "src/lower/tests/inlining.rs",
        "src/lower/tests/instances.rs",
        "src/lower/tests/loops.rs",
        "src/lower/tests/modules.rs",
        "src/lower/tests/mount.rs",
        "src/lower/tests/props.rs",
        "src/lower/tests/render_conditions.rs",
        "src/lower/tests/repeaters.rs",
        "src/lower/tests/script.rs",
        "src/lower/tests/scroll_items.rs",
        "src/lower/tests/scroll_link.rs",
        "src/lower/tests/styles.rs",
        "src/lower/tests/symbols.rs",
        "src/lower/tests/tabs.rs",
        "src/lower/tests/text.rs",
        "src/lower/tests/transitions.rs",
        "src/lower/tests/unroll.rs",
        "src/lower/tests/web_fidelity.rs",
        "src/lower/top_level.rs",
        "src/lower/trans.rs",
        "src/lower/tree.rs",
        "src/lower/try_catch.rs",
        "src/lower/validate.rs",
        "src/prerender.rs",
        "src/prescan.rs",
        "src/resolver.rs",
        "src/span_table.rs",
        "src/tests.rs",
        "src/tests/actions.rs",
        "src/tests/attrs.rs",
        "src/tests/components.rs",
        "src/tests/dialects.rs",
        "src/tests/elements.rs",
        "src/tests/entry.rs",
        "src/tests/fix.rs",
        "src/tests/forms.rs",
        "src/tests/hooks.rs",
        "src/tests/libraries.rs",
        "src/tests/prerender.rs",
        "src/tests/top_level.rs",
    ],
    compile_data = [
        "src/prelude.js",
        "src/prelude_head.js",
    ],
    edition = "2021",
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/styles:aether_styles",
        "//deps/rust:boa_engine",
        "//deps/rust:oxc_allocator",
        "//deps/rust:oxc_ast",
        "//deps/rust:oxc_ast_visit",
        "//deps/rust:oxc_codegen",
        "//deps/rust:oxc_diagnostics",
        "//deps/rust:oxc_parser",
        "//deps/rust:oxc_semantic",
        "//deps/rust:oxc_span",
        "//deps/rust:oxc_syntax",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views:aether_native_view_aot_registry",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_lfh",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
        "//protocol/wire:aether_wire",
    ],
)

rust_test(
    name = "aether_compiler_test",
    srcs = [
        "src/driver.rs",
        "src/expr.rs",
        "src/expr/const_fold.rs",
        "src/expr/frames.rs",
        "src/expr/lower.rs",
        "src/expr/lower/calls.rs",
        "src/expr/lower/desugar.rs",
        "src/expr/lower/format_locale.rs",
        "src/expr/lower/helpers.rs",
        "src/expr/lower/hygiene.rs",
        "src/expr/lower/media.rs",
        "src/expr/lower/members.rs",
        "src/expr/lower/regex.rs",
        "src/expr/lower/viewport.rs",
        "src/expr/vocab.rs",
        "src/ffi.rs",
        "src/fix.rs",
        "src/lib.rs",
        "src/limits.rs",
        "src/lower.rs",
        "src/lower/actions.rs",
        "src/lower/agents.rs",
        "src/lower/attr_table.rs",
        "src/lower/attrs.rs",
        "src/lower/blocks.rs",
        "src/lower/body_loops.rs",
        "src/lower/builtins.rs",
        "src/lower/class_names.rs",
        "src/lower/collapsing_header.rs",
        "src/lower/command_args.rs",
        "src/lower/command_table.rs",
        "src/lower/commands.rs",
        "src/lower/components.rs",
        "src/lower/continuations.rs",
        "src/lower/custom_hooks.rs",
        "src/lower/derived_cel.rs",
        "src/lower/dialog.rs",
        "src/lower/element.rs",
        "src/lower/endpoints.rs",
        "src/lower/entities.rs",
        "src/lower/fetch_errors.rs",
        "src/lower/graphics.rs",
        "src/lower/hooks.rs",
        "src/lower/i18n.rs",
        "src/lower/jsx_lookup.rs",
        "src/lower/lifecycle.rs",
        "src/lower/loops.rs",
        "src/lower/media.rs",
        "src/lower/modules.rs",
        "src/lower/mount.rs",
        "src/lower/native_view_aot.rs",
        "src/lower/package_modules.rs",
        "src/lower/picture.rs",
        "src/lower/props.rs",
        "src/lower/repeater.rs",
        "src/lower/repeater/callback.rs",
        "src/lower/repeater/filter.rs",
        "src/lower/repeater/unroll.rs",
        "src/lower/script.rs",
        "src/lower/script/emit.rs",
        "src/lower/script/fold.rs",
        "src/lower/script/host_functions.rs",
        "src/lower/script/shapes.rs",
        "src/lower/script/standalone.rs",
        "src/lower/scroll_link.rs",
        "src/lower/scroll_transition.rs",
        "src/lower/snapshot.rs",
        "src/lower/static_eval.rs",
        "src/lower/styled_runs.rs",
        "src/lower/styles.rs",
        "src/lower/symbols.rs",
        "src/lower/tabs.rs",
        "src/lower/test_support.rs",
        "src/lower/tests.rs",
        "src/lower/tests/agents.rs",
        "src/lower/tests/attrs.rs",
        "src/lower/tests/builtins.rs",
        "src/lower/tests/camera.rs",
        "src/lower/tests/commands.rs",
        "src/lower/tests/conditional.rs",
        "src/lower/tests/const_fold.rs",
        "src/lower/tests/desugar.rs",
        "src/lower/tests/diagnostics.rs",
        "src/lower/tests/element.rs",
        "src/lower/tests/endpoints.rs",
        "src/lower/tests/expr.rs",
        "src/lower/tests/gestures.rs",
        "src/lower/tests/graphics.rs",
        "src/lower/tests/handlers.rs",
        "src/lower/tests/hooks.rs",
        "src/lower/tests/inlining.rs",
        "src/lower/tests/instances.rs",
        "src/lower/tests/loops.rs",
        "src/lower/tests/modules.rs",
        "src/lower/tests/mount.rs",
        "src/lower/tests/props.rs",
        "src/lower/tests/render_conditions.rs",
        "src/lower/tests/repeaters.rs",
        "src/lower/tests/script.rs",
        "src/lower/tests/scroll_items.rs",
        "src/lower/tests/scroll_link.rs",
        "src/lower/tests/styles.rs",
        "src/lower/tests/symbols.rs",
        "src/lower/tests/tabs.rs",
        "src/lower/tests/text.rs",
        "src/lower/tests/transitions.rs",
        "src/lower/tests/unroll.rs",
        "src/lower/tests/web_fidelity.rs",
        "src/lower/top_level.rs",
        "src/lower/trans.rs",
        "src/lower/tree.rs",
        "src/lower/try_catch.rs",
        "src/lower/validate.rs",
        "src/prerender.rs",
        "src/prescan.rs",
        "src/resolver.rs",
        "src/span_table.rs",
        "src/tests.rs",
        "src/tests/actions.rs",
        "src/tests/attrs.rs",
        "src/tests/components.rs",
        "src/tests/dialects.rs",
        "src/tests/elements.rs",
        "src/tests/entry.rs",
        "src/tests/fix.rs",
        "src/tests/forms.rs",
        "src/tests/hooks.rs",
        "src/tests/libraries.rs",
        "src/tests/prerender.rs",
        "src/tests/top_level.rs",
    ],
    compile_data = [
        "src/prelude.js",
        "src/prelude_head.js",
    ],
    edition = "2021",
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//common/material_icons:aether_material_icons",
        "//compilers/i18n_catalog:aether_i18n_catalog",
        "//compilers/styles:aether_styles",
        "//deps/rust:boa_engine",
        "//deps/rust:oxc_allocator",
        "//deps/rust:oxc_ast",
        "//deps/rust:oxc_ast_visit",
        "//deps/rust:oxc_codegen",
        "//deps/rust:oxc_diagnostics",
        "//deps/rust:oxc_parser",
        "//deps/rust:oxc_semantic",
        "//deps/rust:oxc_span",
        "//deps/rust:oxc_syntax",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//native_views:aether_native_view_aot_registry",
        "//native_views/registry:aether_native_view_registry",
        "//protocol:aether_lfh",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol/style_kv:aether_style_kv",
        "//protocol/wire:aether_wire",
    ],
)

rust_binary(
    name = "aether_compiler_cli",
    srcs = ["src/main.rs"],
    data = [
        "//core:hermetic_test_fonts",
    ],
    edition = "2021",
    deps = [
        ":aether_compiler",
        "//deps/rust:serde_json",
        "//tools:aether_render_lib",
    ],
)

# One compiled screen per route of the reference application and the blank
# template, at testdata/golden/<app>/<route>.pb, compared bytes-first by
# `aether_compiler_route_test`. Regenerate with testdata/update_goldens.sh;
# see tests/route_goldens_test.rs.
filegroup(
    name = "route_goldens",
    srcs = glob(
        ["testdata/golden/**/*.pb"],
        allow_empty = True,
    ),
)

# The route goldens (and the core's search dashboard fixture) as native clients receive them:
# linked with the reference app's stylesheet into one StyleTable, `native/style_table.pb`, which a
# client test loads before mounting `native/<app>/<route>.pb`. The client styles nodes only through
# the table, so this, not `route_goldens`, is what the client tests mount.
_NATIVE_GOLDEN_SRCS = glob(
    ["testdata/golden/**/*.pb"],
    allow_empty = True,
)

_MD_GOLDEN_NAMES = [
    "01_prose_and_headings.pb",
    "02_lists_and_tables.pb",
    "03_code_and_diagrams.pb",
    "04_callouts_and_details.pb",
    "05_tabs_and_state.pb",
    "06_links_and_media.pb",
    "07_doc_shell_navigation.pb",
]

genrule(
    name = "route_goldens_native",
    srcs = _NATIVE_GOLDEN_SRCS + [
        "//apps/aetherux/src/styles:tokens.android.json",
        "//apps/aetherux/src/styles:tokens.ios.json",
        "//apps/aetherux/src/styles:tokens.windows.json",
        "//apps/aetherux/src/styles:tokens.json",
        "//apps/aetherux/src/styles:tokens.map.json",
        "//apps/aetherux/src/styles:global.css",
        "//apps/aetherux/src/styles:theme.css",
        "//apps/aetherux/src/styles:theme.web.css",
        "//compilers/md:screen_goldens",
        "//core:styles/tokens.json",
        "//core:styles/tokens.map.json",
        "//core:test/search_dashboard.pb",
        "//conformance:testdata/test_fonts.css",
        "//core:hermetic_test_fonts",
    ],
    # The app's design tokens as each native client receives them (`LayoutResponse.tokens`):
    # the routes' `var(--token)` sizes and colors resolve the way the web reference resolves them.
    # `native/testfonts/` holds the same tokens with the conformance test fonts
    # (`conformance/testdata/test_fonts.css`) as the app's bundled default faces: the
    # cross-platform comparisons draw every platform's text with them.
    outs = ["native/style_table.pb"] + [
        "native/" + p[len("testdata/golden/"):]
        for p in _NATIVE_GOLDEN_SRCS
    ] + [
        "native/" + p
        for p in _MD_GOLDEN_NAMES
    ] + [
        "native/search_dashboard.pb",
        "native/tokens.android.pb",
        "native/tokens.ios.pb",
        "native/tokens.windows.pb",
        "native/testfonts/tokens.android.pb",
        "native/testfonts/tokens.ios.pb",
        "native/testfonts/tokens.windows.pb",
    ],
    cmd = " ".join([
        "$(execpath //compilers/styles:link_route_goldens)",
        "--css $(execpath //apps/aetherux/src/styles:global.css)",
        "--strip_prefix %s/testdata/golden/" % package_name(),
        "--out_dir $(RULEDIR)/native",
        " ".join(["$(execpath %s)" % p for p in _NATIVE_GOLDEN_SRCS]),
        "$(execpath //core:test/search_dashboard.pb)",
        "$(locations //compilers/md:screen_goldens)",
        "&& $(execpath //tools:aether_bundler) --native-tokens",
        "$$(dirname $(execpath //apps/aetherux/src/styles:tokens.json))/..",
        "$(RULEDIR)/native",
        "&& mkdir -p $(RULEDIR)/native/testfonts",
        "&& AETHER_FONTS_GENDIR=$(GENDIR) AETHER_FONTS_BINDIR=$(BINDIR) $(execpath //tools:aether_bundler) --native-tokens",
        "$$(dirname $(execpath //apps/aetherux/src/styles:tokens.json))/..",
        "$(RULEDIR)/native/testfonts",
        "--fonts-css $(execpath //conformance:testdata/test_fonts.css)",
    ]),
    tools = [
        "//compilers/styles:link_route_goldens",
        "//tools:aether_bundler",
    ],
)

# The same screens in text format, one .textpb next to each .pb, so a golden
# change is reviewable. Generated from the .pb by testdata/golden_text.py.
filegroup(
    name = "route_golden_texts",
    srcs = glob(
        ["testdata/golden/**/*.textpb"],
        allow_empty = True,
    ),
)

py_binary(
    name = "golden_text",
    srcs = ["testdata/golden_text.py"],
    data = [":route_goldens"],
    main = "testdata/golden_text.py",
    deps = [
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

# Every .textpb is the decoding of its .pb.
py_test(
    name = "aether_compiler_golden_text_test",
    srcs = ["testdata/golden_text.py"],
    data = [
        ":route_golden_texts",
        ":route_goldens",
    ],
    main = "testdata/golden_text.py",
    deps = [
        "//deps/proto:protobuf_python",
        "//protocol:layout_py_pb2",
    ],
)

rust_test(
    name = "aether_compiler_route_test",
    srcs = ["tests/route_goldens_test.rs"],
    data = [
        ":route_goldens",
        "//apps/aetherux:corpus_sources",
        "//apps/templates/blank:template_sources",
        "//native_views:manifests",
        "//server/studio:aether_app_config.json",
        "//server/studio:studio_app_sources",
    ],
    edition = "2021",
    env = {
        # The project root, as `tools/dev_runner.py` sets it: native-view props are
        # typed from `native_views/*/aether_native_view.json` as in a real build.
        "AETHER_ROOT": project_path(),
        "AETHER_APP_ROOT": project_path("apps/aetherux"),
        "AETHER_TEMPLATE_ROOT": project_path("apps/templates/blank"),
        "AETHER_STUDIO_ROOT": project_path("server/studio"),
        "AETHER_GOLDEN_DIR": package_name() + "/testdata/golden",
    },
    deps = [
        ":aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Adversarial inputs: every construct that can nest, recurse or expand without
# bound must end in a diagnostic, never in a dead process. See tests/limits_test.rs.
rust_test(
    name = "aether_compiler_limits_test",
    size = "medium",
    srcs = ["tests/limits_test.rs"],
    compile_data = ["README.md"],
    edition = "2021",
    deps = [
        ":aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# What a compile may read on behalf of a relative import, at every entry point
# (library, in-memory text, C ABI, CLI preloader): nothing outside the source
# root (AE1061); an unreadable module is AE1062 and an unreadable or invalid
# JSON import is AE1063. See tests/confinement_test.rs.
rust_test(
    name = "aether_compiler_confinement_test",
    srcs = ["tests/confinement_test.rs"],
    edition = "2021",
    deps = [
        ":aether_compiler",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Injection closes, end to end (compile -> single-pass SSR -> full page):
# hostile strings in every author channel, and the page checked structurally.
# See tests/injection_test.rs.
rust_test(
    name = "aether_compiler_injection_test",
    srcs = ["tests/injection_test.rs"],
    edition = "2021",
    deps = [
        ":aether_compiler",
        "//deps/rust:oxc_allocator",
        "//deps/rust:oxc_ast",
        "//deps/rust:oxc_ast_visit",
        "//deps/rust:oxc_parser",
        "//deps/rust:oxc_span",
        "//deps/rust:serde_json",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

exports_files([
    "README.md",
    "testdata/update_goldens.sh",
])

# The crate's own sources as data, for the tests that measure them
# (tests/ratchets_test.rs) or scan them (tests/catalog_test.rs).
filegroup(
    name = "crate_sources",
    srcs = glob(["src/**/*.rs"]),
)

# Hand-written inputs under testdata/fixtures/<group>/, each with a
# `// @directive` header saying how it compiles and what must come out.
# The format is documented in tests/support/mod.rs.
filegroup(
    name = "fixtures",
    srcs = glob(
        ["testdata/fixtures/**"],
        allow_empty = True,
    ),
)

# Sizes and the panic surface of the production code may go down, never up.
# See tests/ratchets_test.rs.
rust_test(
    name = "aether_compiler_ratchets_test",
    srcs = [
        "tests/ratchets_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/ratchets_test.rs",
    data = [":crate_sources"],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# The defects the review reproduced, as fixtures that say what a correct
# compiler does with them; each carries a `@known-gap` marker until the stage
# that fixes it. See tests/defects_test.rs.
rust_test(
    name = "aether_compiler_defects_test",
    srcs = [
        "tests/defects_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/defects_test.rs",
    data = [":fixtures"],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# Every emitted script -- the module and each action payload, of every route
# golden and every fixture -- re-parses with oxc. See tests/emitted_js_test.rs.
rust_test(
    name = "aether_compiler_emitted_js_test",
    srcs = [
        "tests/emitted_js_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/emitted_js_test.rs",
    data = [
        ":fixtures",
        ":route_goldens",
    ],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# Every binding of every route golden and fixture uses only the vocabulary
# (src/vocabulary.rs) and prints through the web emitter as JavaScript the
# page can run. See tests/vocabulary_test.rs.
rust_test(
    name = "aether_compiler_vocabulary_test",
    srcs = [
        "tests/support/mod.rs",
        "tests/vocabulary_test.rs",
    ],
    crate_root = "tests/vocabulary_test.rs",
    data = [
        "README.md",
        ":fixtures",
        ":route_goldens",
    ],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS + [
        "//client/web/ssr:aether_web_ssr",
        "//deps/rust:oxc_ast",
    ],
)

# Every test that runs the CLI or walks the route corpus needs these.
CORPUS_DATA = [
    ":aether_compiler_cli",
    ":route_goldens",
    "//apps/aetherux:corpus_sources",
    "//apps/templates/blank:template_sources",
]

CORPUS_ENV = {
    "AETHER_JSX_CRATE_DIR": package_name(),
    "AETHER_APP_ROOT": project_path("apps/aetherux"),
    "AETHER_TEMPLATE_ROOT": project_path("apps/templates/blank"),
}

# Same source, same options, same bytes: every fixture in every profile, twice
# in-process and across a fresh process; and the CLI's bytes are the library's
# for every route. See tests/determinism_test.rs.
filegroup(
    name = "conformance",
    srcs = glob(
        ["testdata/conformance/**"],
        allow_empty = True,
    ),
    # core's `aether_core_test` runs the evaluators against the corpus.
    visibility = ["//:__subpackages__"],
)

rust_test(
    name = "aether_compiler_conformance_test",
    srcs = [
        "tests/conformance_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/conformance_test.rs",
    data = [
        ":conformance",
        ":fixtures",
    ],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# See tests/differential_test.rs: the composed corpus (refactor plan 6.5),
# generated the same way and consumed by the same core test.
rust_test(
    name = "aether_compiler_differential_test",
    srcs = [
        "tests/differential_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/differential_test.rs",
    data = [
        ":conformance",
        ":fixtures",
    ],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

rust_test(
    name = "aether_compiler_determinism_test",
    size = "medium",
    srcs = [
        "tests/determinism_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/determinism_test.rs",
    data = [":fixtures"] + CORPUS_DATA,
    edition = "2021",
    env = CORPUS_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# Every diagnostic code production code can emit has a fixture under
# testdata/fixtures/diagnostics/ that produces it. See tests/catalog_test.rs.
rust_test(
    name = "aether_compiler_catalog_test",
    srcs = [
        "tests/catalog_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/catalog_test.rs",
    data = [
        ":crate_sources",
        ":fixtures",
    ] + CORPUS_DATA,
    edition = "2021",
    env = CORPUS_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# The CLI as a process: usage errors, each profile's exit code and stderr,
# `--scripting`, `--state`, and a route's bytes against its golden.
# See tests/cli_test.rs.
rust_test(
    name = "aether_compiler_cli_test",
    srcs = [
        "tests/cli_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/cli_test.rs",
    data = [":fixtures"] + CORPUS_DATA,
    edition = "2021",
    env = CORPUS_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# The compiler as a process on hostile input: mutants of every fixture,
# grammar-guided screens built from the vocabulary table, and shaped inputs
# (nesting past every limit, a megabyte literal, a file that imports itself),
# each compiled twice. No crash, no hang, and the same bytes both times.
# See tests/fuzz_test.rs.
rust_test(
    name = "aether_compiler_fuzz_test",
    size = "medium",
    srcs = [
        "tests/fuzz_test.rs",
        "tests/support/mod.rs",
    ],
    crate_root = "tests/fuzz_test.rs",
    data = [
        ":aether_compiler_cli",
        ":fixtures",
    ],
    edition = "2021",
    env = CRATE_DIR_ENV,
    deps = TEST_SUPPORT_DEPS,
)

# Read by //conformance:native_view_names_lint_test.
filegroup(
    name = "lint_sources",
    srcs = ["BUILD"] + glob([
        "src/**/*.js",
        "src/**/*.rs",
    ]),
)
