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

# Bazel targets for building aetherux companion scripts and assets.

load("//:defs.bzl", "aether_app_dist")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "aether_app_config.json",
    "locales/en.json",
    "src/debug.tsx",
    "src/dev_menu.tsx",
    "src/error.tsx",
    "src/icon.svg",
    "src/index.tsx",
    "src/native_views/CustomCard/fallback.tsx",
    "src/native_views/CustomCard/index.d.ts",
    "src/images/aetherux_icon_black.svg",
    "src/images/aetherux_icon_white.svg",
    "src/images/aetherux_logo_black.svg",
    "src/images/aetherux_logo_white.svg",
    "src/images/bath.png",
    "src/images/brighton.png",
    "src/images/oxford.png",
    "src/resources/delta_append.json",
    "src/resources/delta_remove.json",
    "src/resources/delta_update.json",
    "src/resources/initial_feed.json",
    "src/resources/mutation_ack.json",
])

# The authored source corpus, for tests that compile the reference application
# rather than inspecting the bundler's output. `dist/` is deliberately not
# included: none of it is checked in, so a test reading it would see a full
# corpus only on a machine that had just run a build.
#
# `src/jsx` is its own package, so the glob below cannot reach into it.
filegroup(
    name = "corpus_sources",
    srcs = [
        "BUILD",
        "aether_app_config.json",
        "src/icon.svg",
    ] + glob([
        "locales/**/*.json",
        "src/.well-known/*",
        "src/**/*.tsx",
        "src/**/*.md",
        "src/images/**/*",
        "src/native_views/**/*",
        "src/resources/**/*",
    ]) + [
        "//apps/aetherux/src/compose:compose_sources",
        "//apps/aetherux/src/flutter:flutter_sources",
        "//apps/aetherux/src/jsx:jsx_sources",
        "//apps/aetherux/src/styles:styles_files",
        "//apps/aetherux/src/swiftui:swiftui_sources",
    ],
    visibility = ["//visibility:public"],
)

# i18next JSON v4 message catalogs (`i18n.locales_dir`): read by the compilers
# for default messages and key validation, and by the server per request.
# The site docs (all locales), for the docs snippet type-check (`docs_typecheck/`).
filegroup(
    name = "docs_markdown",
    srcs = glob(["src/docs/**/*.md"]),
    visibility = [
        "//:__subpackages__",
    ],
)

filegroup(
    name = "locales",
    srcs = glob(["locales/**/*.json"]),
    visibility = ["//visibility:public"],
)

# Hermetic compilation of theme assets for local dev server (outside `dist/`,
# which `:dist` declares as a directory).
genrule(
    name = "compile_ts_es_v3",
    srcs = [
        "//apps/aetherux/src/styles:global.css",
    ],
    outs = [
        "theme/styles/global.kt",
    ],
    cmd = "$(execpath //tools:build_app_bin) --generate-theme-kt --css $(execpath //apps/aetherux/src/styles:global.css) --out $@",
    tools = ["//tools:build_app_bin"],
)

_DIST_SRCS = glob([
    "src/.well-known/*",
    "src/**/*",
]) + [
    "//apps/aetherux/src/compose:compose_sources",
    "//apps/aetherux/src/flutter:flutter_sources",
    "//apps/aetherux/src/jsx:jsx_sources",
    "//apps/aetherux/src/swiftui:swiftui_sources",
]

_DIST_DATA = [
    "aether_app_config.json",
    # Checked (never written) by the native view staging step.
    "client_versions.json",
    ":locales",
    "//apps/aetherux/src/styles:styles_files",
    "//core:styles",
    "//protocol:dictionary_files",
]

# Hermetic compilation of the full application distribution bundle in Bazel (TreeArtifact)
aether_app_dist(
    name = "dist",
    srcs = _DIST_SRCS,
    config = "aether_app_config.json",
    data = _DIST_DATA,
    entry_src = "src/index.tsx",
    native_view_vendor = ["//native_views:three_live_web_vendor"],
    out_dir_name = "dist",
)

# The static demo published at https://aetherux.dev/apps/aetherux/ by
# .github/workflows/aetherux_dev_site.yml: a production build under that base
# path. GitHub Pages resolves `/docs` to `docs.html` only by guessing (and
# redirects it to `docs/` when that directory exists too), so pages link and
# show routes as `<route>.html`, which every static host serves as is.
aether_app_dist(
    name = "pages_dist",
    srcs = _DIST_SRCS,
    base_path = "/apps/aetherux",
    config = "aether_app_config.json",
    data = _DIST_DATA,
    entry_src = "src/index.tsx",
    mode = "production",
    native_view_vendor = ["//native_views:three_live_web_vendor"],
    out_dir_name = "pages_dist",
    url_style = "html",
)
