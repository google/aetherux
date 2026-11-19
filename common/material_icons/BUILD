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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# Every Material icon name and its glyph outline, read from the Material Icons font
# (Apache 2.0; the font Flutter's `Icons.*` draw from). Dev-time tools only: compilers
# validate icon names with it and `aether_render` draws icons from it. Kept out of
# `aether_common`, which ships in the client runtimes.
filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "src/catalog_tables.rs",
        "src/custom_svg.rs",
        "src/lib.rs",
        "src/material_symbols.rs",
        "tools/catalog_icon_tables.rs",
    ],
)

filegroup(
    name = "icon_fonts",
    srcs = [
        "//third_party/dart_lang/flutter/material_fonts:MaterialIcons-Extended.ttf",
        "//third_party/googlefonts/api/apache:materialsymbolsoutlined/MaterialSymbolsOutlined[FILL,GRAD,opsz,wght]_ttf",
        "//third_party/googlefonts/api/apache:materialsymbolsrounded/MaterialSymbolsRounded[FILL,GRAD,opsz,wght]_ttf",
        "//third_party/googlefonts/api/apache:materialsymbolssharp/MaterialSymbolsSharp[FILL,GRAD,opsz,wght]_ttf",
    ],
    visibility = ["//visibility:public"],
)

rust_library(
    name = "aether_material_icons",
    srcs = [
        "src/catalog_tables.rs",
        "src/custom_svg.rs",
        "src/lib.rs",
        "src/material_symbols.rs",
    ],
    data = [":icon_fonts"],
    edition = "2021",
    deps = [
        "//common:aether_common",
        "@crate_index//:kurbo",
        "@crate_index//:skrifa",
        "@crate_index//:sleipnir",
        "@crate_index//:ttf_parser",
        "@crate_index//:usvg",
    ],
)

rust_test(
    name = "aether_material_icons_test",
    crate = ":aether_material_icons",
    data = [
        "//client/android/compose:sdk/src/com/google/aetherux/render/CatalogIconPaths.kt",
        "//client/flutter/sdk:lib/src/widgets/catalog_icon_data.dart",
        "//client/web/ssr:src/html/catalog_icon_paths.rs",
        "//third_party/dart_lang/flutter/material_fonts:MaterialIcons-Extended.ttf",
        "//third_party/googlefonts/api/apache:materialsymbolsoutlined/MaterialSymbolsOutlined[FILL,GRAD,opsz,wght]_ttf",
        "//third_party/googlefonts/api/apache:materialsymbolsrounded/MaterialSymbolsRounded[FILL,GRAD,opsz,wght]_ttf",
        "//third_party/googlefonts/api/apache:materialsymbolssharp/MaterialSymbolsSharp[FILL,GRAD,opsz,wght]_ttf",
    ],
    env = {
        "CATALOG_ICONS_KOTLIN": "$(rootpath //client/android/compose:sdk/src/com/google/aetherux/render/CatalogIconPaths.kt)",
        "CATALOG_ICONS_DART": "$(rootpath //client/flutter/sdk:lib/src/widgets/catalog_icon_data.dart)",
        "CATALOG_ICONS_RUST": "$(rootpath //client/web/ssr:src/html/catalog_icon_paths.rs)",
    },
)

# Rewrites the per-client catalog icon tables (Android, Flutter, web SSR):
#   bazel run :catalog_icon_tables -- --root "$PWD/<repository root>"
rust_binary(
    name = "catalog_icon_tables",
    srcs = ["tools/catalog_icon_tables.rs"],
    data = ["//third_party/dart_lang/flutter/material_fonts:MaterialIcons-Extended.ttf"],
    edition = "2021",
    deps = [":aether_material_icons"],
)
