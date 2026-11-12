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

load("//compilers/kt:defs.bzl", "aether_bundle_compile")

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
