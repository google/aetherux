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

load("//build_defs:apple.bzl", "ios_build_test", "swift_library")
load("//compilers/swiftui:defs.bzl", "aether_swift_bundle_compile")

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
    name = "index_pb",
    srcs = [
        "index.swift",
        "//apps/aetherux/src/styles:global.css",
    ],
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

# Type-checks the showcase as Swift against the real iOS SDK (SwiftUI, AVKit, WebKit) and
# `compilers/swiftui/lib/AetherSwiftDSL.swift`, so every screen is code an iOS developer could
# compile. Two generated sources stand in for what Xcode would provide:
#
# - `GlobalCssStyles.swift`: the class-name modifiers (`.tutorialTitleLarge()`) the compiler maps
#   onto `global.css` classes (`compilers/swiftui/src/lower/modifiers.rs`).
# - Each screen's `@Screen(...)` / `@McpApp(...)` attribute becomes a `fileprivate let` calling
#   `AetherScreenMetadata(...)` / `AetherMcpAppMetadata(...)` with the same arguments, since the
#   macros' Xcode plugin isn't built here (`compilers/swiftui/testdata/typecheck/ScreenMetadata.swift`).
_SHOWCASE_SWIFT_SRCS = glob(["*.swift"])

genrule(
    name = "global_css_styles_swift",
    srcs = ["//apps/aetherux/src/styles:global.css"],
    outs = ["generated/GlobalCssStyles.swift"],
    cmd = "(printf 'import SwiftUI\\n\\nextension View {\\n'; " +
          "sed -E 's:/\\*([^*]|\\*+[^*/])*\\*+/::g' $< | grep -oE '\\.[a-z][a-z0-9-]*[a-z0-9]' | sort -u | " +
          "awk '{ r = substr($$0, 2); while (match(r, /-[a-z0-9]/)) r = substr(r, 1, RSTART - 1) toupper(substr(r, RSTART + 1, 1)) substr(r, RSTART + 2); printf \"  func %s() -> some View { self }\\n\", r }'; " +
          "printf '}\\n') > $@",
)

genrule(
    name = "showcase_typecheck_srcs",
    srcs = _SHOWCASE_SWIFT_SRCS,
    outs = ["typecheck/" + f for f in _SHOWCASE_SWIFT_SRCS],
    cmd = "for f in $(SRCS); do " +
          "sed -E 's/^@Screen\\(/fileprivate let aetherScreenMetadata = AetherScreenMetadata(/; " +
          "s/^@McpApp\\(/fileprivate let aetherMcpAppMetadata = AetherMcpAppMetadata(/' " +
          "$$f > $(RULEDIR)/typecheck/$$(basename $$f); done",
)

swift_library(
    name = "showcase_typecheck",
    srcs = [
        ":global_css_styles_swift",
        ":showcase_typecheck_srcs",
        "//compilers/swiftui:aether_swift_dsl_srcs",
        "//compilers/swiftui:testdata/typecheck/ScreenMetadata.swift",
    ],
    tags = ["manual"],
    deps = [
        "//deps/apple:AVKit",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:UniformTypeIdentifiers",
        "//deps/apple:WebKit",
    ],
)

ios_build_test(
    name = "showcase_typecheck_test",
    minimum_os_version = "26.0",
    targets = [":showcase_typecheck"],
)
