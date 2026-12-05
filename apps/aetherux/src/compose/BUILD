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

load("//build_defs:android.bzl", "android_library")
load("//build_defs:testing.bzl", "build_test")
load("//compilers/compose:defs.bzl", "aether_bundle_compile")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(glob(["**/*"]))

filegroup(
    name = "compose_sources",
    srcs = glob(["**/*"]),
)

aether_bundle_compile(
    name = "index_pb",
    srcs = [
        "index.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose.index",
)

aether_bundle_compile(
    name = "00_overview_hub_pb",
    srcs = [
        "00_overview_hub.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._00_overview_hub",
)

aether_bundle_compile(
    name = "01_layout_fundamentals_pb",
    srcs = [
        "01_layout_fundamentals.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._01_layout_fundamentals",
)

aether_bundle_compile(
    name = "02_interactive_states_pb",
    srcs = [
        "02_interactive_states.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._02_interactive_states",
)

aether_bundle_compile(
    name = "03_design_tokens_theming_pb",
    srcs = [
        "03_design_tokens_theming.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._03_design_tokens_theming",
)

aether_bundle_compile(
    name = "04_navigation_routing_pb",
    srcs = [
        "04_navigation_routing.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._04_navigation_routing",
)

aether_bundle_compile(
    name = "05_scroll_repeating_feeds_pb",
    srcs = [
        "05_scroll_repeating_feeds.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._05_scroll_repeating_feeds",
)

aether_bundle_compile(
    name = "06_gestures_animations_pb",
    srcs = [
        "06_gestures_animations.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._06_gestures_animations",
)

aether_bundle_compile(
    name = "07_vector_canvas_pb",
    srcs = [
        "07_vector_canvas.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._07_vector_canvas",
)

aether_bundle_compile(
    name = "08_rich_third_party_views_pb",
    srcs = [
        "08_rich_third_party_views.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._08_rich_third_party_views",
)

aether_bundle_compile(
    name = "09_todomvc_pb",
    srcs = [
        "09_todomvc.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._09_todomvc",
)

aether_bundle_compile(
    name = "10_device_integrations_pb",
    srcs = [
        "10_device_integrations.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._10_device_integrations",
)

aether_bundle_compile(
    name = "11_inpage_navigation_pb",
    srcs = [
        "11_inpage_navigation.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._11_inpage_navigation",
)

aether_bundle_compile(
    name = "12_streaming_ssr_pb",
    srcs = [
        "12_streaming_ssr.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._12_streaming_ssr",
)

aether_bundle_compile(
    name = "13_component_gallery_pb",
    srcs = [
        "13_component_gallery.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._13_component_gallery",
)

aether_bundle_compile(
    name = "14_offline_pb",
    srcs = [
        "14_offline.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._14_offline",
)

aether_bundle_compile(
    name = "15_async_resources_pb",
    srcs = [
        "15_async_resources.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._15_async_resources",
)

aether_bundle_compile(
    name = "16_entities_pb",
    srcs = [
        "16_entities.kt",
        "TutorialHeader.kt",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._16_entities",
)

aether_bundle_compile(
    name = "17_i18n_pb",
    srcs = [
        "17_i18n.kt",
        "TutorialHeader.kt",
        "//apps/aetherux:aether_app_config.json",
        "//apps/aetherux:locales",
        "//apps/aetherux/src/styles:global.css",
    ],
    script_class_name = "demo.compose._17_i18n",
)

# Type-checks the showcase as Kotlin against `com.google.aetherux` and real AndroidX Compose,
# so every screen is code an Android developer could compile. `com.google.aetherux.styles`
# is the class-name modifiers the bundler generates from `global.css`
# (`client/web/ssr/src/css_bundle.rs`).
genrule(
    name = "global_css_styles_kt",
    srcs = ["//apps/aetherux/src/styles:global.css"],
    outs = ["generated/GlobalCssStyles.kt"],
    cmd = "(printf 'package com.google.aetherux.styles\\n\\nimport androidx.compose.ui.Modifier\\nimport com.google.aetherux.className\\n\\n'; " +
          "sed -E 's:/\\*([^*]|\\*+[^*/])*\\*+/::g' $< | grep -oE '\\.[a-z][a-z0-9-]*[a-z0-9]' | sort -u | " +
          "awk '{ s = substr($$0, 2); r = s; while (match(r, /-[a-z0-9]/)) r = substr(r, 1, RSTART - 1) toupper(substr(r, RSTART + 1, 1)) substr(r, RSTART + 2); printf \"fun Modifier.%s(): Modifier = this.className(\\\"%s\\\")\\n\\n\", r, s }') > $@",
)

android_library(
    name = "showcase_typecheck",
    # Test-only: `index.kt` uses Google's code scanner, checked against test-only signatures.
    testonly = True,
    srcs = glob(["*.kt"]) + [":global_css_styles_kt"],
    # Route filenames are numbered (`13_component_gallery.kt`) and this manifestless type-check
    # library defaults Android Lint's minSdk to 24 rather than the SDK's API 26 (`ListFormatter`).
    disable_lint_checks = [
        "NewApi",
        "PackageName",
        "TopLevelName",
        "WildcardImport",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//compilers/compose:aether_stubs",
        "//compilers/compose:codescanner_typecheck_stubs",
        "//deps/java:androidx_compose_animation",
        "//deps/java:androidx_compose_animation_animation_core",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_material_icons_core",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_navigation_common",
        "//deps/java:androidx_navigation_compose",
        "//deps/java:androidx_navigation_runtime",
        "//deps/java:coil_compose",
    ],
)

build_test(
    name = "showcase_typecheck_test",
    targets = [":showcase_typecheck"],
)
