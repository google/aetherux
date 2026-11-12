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

load("//compilers/swift:defs.bzl", "aether_swift_bundle_compile")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(glob(["**/*"]))

filegroup(
    name = "swiftui_sources",
    srcs = glob(["**/*"]),
)

aether_swift_bundle_compile(
    name = "00_overview_hub_pb",
    srcs = [
        "00_overview_hub.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "01_layout_fundamentals_pb",
    srcs = [
        "01_layout_fundamentals.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "02_interactive_states_pb",
    srcs = [
        "02_interactive_states.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "03_design_tokens_theming_pb",
    srcs = [
        "03_design_tokens_theming.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "04_navigation_routing_pb",
    srcs = [
        "04_navigation_routing.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "05_scroll_repeating_feeds_pb",
    srcs = [
        "05_scroll_repeating_feeds.mock.json",
        "05_scroll_repeating_feeds.swift",
        "TutorialHeader.swift",
        "lazy_feed_item.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "06_gestures_animations_pb",
    srcs = [
        "06_gestures_animations.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "07_vector_canvas_pb",
    srcs = [
        "07_vector_canvas.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "08_rich_third_party_views_pb",
    srcs = [
        "08_rich_third_party_views.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "09_todomvc_pb",
    srcs = [
        "09_todomvc.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "10_device_integrations_pb",
    srcs = [
        "10_device_integrations.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "11_inpage_navigation_pb",
    srcs = [
        "11_inpage_navigation.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "12_streaming_ssr_pb",
    srcs = [
        "12_streaming_ssr.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "13_component_gallery_pb",
    srcs = [
        "13_component_gallery.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "14_offline_pb",
    srcs = [
        "14_offline.mock.json",
        "14_offline.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "15_async_resources_pb",
    srcs = [
        "15_async_resources.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "16_entities_pb",
    srcs = [
        "16_entities.swift",
        "TutorialHeader.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
)

aether_swift_bundle_compile(
    name = "17_i18n_pb",
    srcs = [
        "17_i18n.swift",
        "TutorialHeader.swift",
        "//apps/aetherux:aether_app_config.json",
        "//apps/aetherux:locales",
        "//apps/aetherux/src/styles:global.css",
    ],
)
