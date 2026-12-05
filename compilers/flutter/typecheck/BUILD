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

# Type-checks the Flutter showcase (`apps/aetherux/src/flutter`) and the Aether
# package stubs (`compilers/flutter/lib`) with the real Dart analyzer against the
# real Flutter SDK, so every screen is code a Flutter developer could compile.
#
# - The Aether and pub stubs are written over the compiler's own Flutter mirror
#   (`lib/widgets.dart`, ...); `flutter_typecheck_sources stubs` retargets them
#   at the real SDK, keeping every signature.
# - Screens import `package:flutter/material.dart` (here `package:material_ui`)
#   and real pub packages where the monorepo has them (`flutter_svg`,
#   `webview_flutter`, `intl`, `http`, `share_plus`, `video_player`); the rest
#   (`mobile_scanner`, `syncfusion_flutter_gauges`, `two_dimensional_scrollables`,
#   `styled_text`, `haptic_feedback`, `flutter_gen` l10n) map onto the stubs.

load("//build_defs:dart.bzl", "dart_library", "dart_package", "dart_package_uri")
load("//build_defs:python.bzl", "py_binary", "py_test")
load("//build_defs:testing.bzl", "build_test")
load("//native_views:dialects.bzl", "FLUTTER_DIALECT_LIBRARIES")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

dart_package(sound_null_safety = True)

py_binary(
    name = "flutter_typecheck_sources",
    srcs = ["flutter_typecheck_sources.py"],
    type_checking = True,
)

py_test(
    name = "flutter_typecheck_sources_test",
    srcs = [
        "flutter_typecheck_sources.py",
        "flutter_typecheck_sources_test.py",
    ],
    main = "flutter_typecheck_sources_test.py",
    type_checking = True,
)

_PKG = dart_package_uri("//compilers/flutter/typecheck")

# The Aether packages and the pub packages the monorepo lacks. Native view packages' stubs
# come from their folders (`native_views/<pkg>/dialects/`).
_STUBS = [
    "aether_annotations",
    "borders",
    "easy_debounce",
    "haptic_feedback",
    "localization",
    "media",
    "mobile_scanner",
    "styled_text",
    "syncfusion_flutter_gauges",
    "two_dimensional_scrollables",
]

_SCREEN_IMPORT_MAP = ",".join([
    "package:flutter/material.dart=package:material_ui/material_ui.dart",
    "package:aether_flutter/=" + _PKG + "/",
    "package:mobile_scanner/mobile_scanner.dart=" + _PKG + "/mobile_scanner.dart",
    "package:syncfusion_flutter_gauges/gauges.dart=" + _PKG + "/syncfusion_flutter_gauges.dart",
    "package:two_dimensional_scrollables/two_dimensional_scrollables.dart=" + _PKG + "/two_dimensional_scrollables.dart",
    "package:styled_text/styled_text.dart=" + _PKG + "/styled_text.dart",
    "package:haptic_feedback/haptic_feedback.dart=" + _PKG + "/haptic_feedback.dart",
    "package:easy_debounce/easy_debounce.dart=" + _PKG + "/easy_debounce.dart",
    "package:flutter_gen/gen_l10n/app_localizations.dart=" + _PKG + "/app_localizations.dart",
    # The monorepo's `package:webview_flutter/webview_flutter.dart` is the pre-4.0 API.
    "package:webview_flutter/webview_flutter.dart=package:webview_flutter/webview_flutter_latest.dart",
])

genrule(
    name = "stub_srcs",
    srcs = ["//compilers/flutter:lib/%s.dart" % s for s in _STUBS] + [
        "//native_views:flutter_dialect_stubs",
    ],
    outs = ["lib/%s.dart" % s for s in _STUBS + FLUTTER_DIALECT_LIBRARIES.values()],
    cmd = "$(location :flutter_typecheck_sources) stubs $(RULEDIR)/lib " +
          "'package:flutter/material.dart=package:material_ui/material_ui.dart' $(SRCS)",
    tools = [":flutter_typecheck_sources"],
)

# What `flutter gen-l10n` generates from the app's catalog.
genrule(
    name = "app_localizations_src",
    srcs = ["//apps/aetherux:locales/en.json"],
    outs = ["lib/app_localizations.dart"],
    cmd = "$(location :flutter_typecheck_sources) l10n $(RULEDIR)/lib '' $(SRCS)",
    tools = [":flutter_typecheck_sources"],
)

dart_library(
    name = "aether_flutter_stubs",
    srcs = [
        ":app_localizations_src",
        ":stub_srcs",
    ],
    required_libs = ["ui"],
    deps = ["//deps/dart:flutter"],
)

_SHOWCASE = [
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
    "17_i18n",
    "global",
    "index",
    "lazy_feed_item",
    "tutorial_header",
]

genrule(
    name = "showcase_srcs",
    srcs = ["//apps/aetherux/src/flutter:%s.dart" % s for s in _SHOWCASE],
    outs = ["lib/showcase/%s.dart" % s for s in _SHOWCASE],
    cmd = "$(location :flutter_typecheck_sources) screens $(RULEDIR)/lib/showcase '" +
          _SCREEN_IMPORT_MAP + "' $(SRCS)",
    tools = [":flutter_typecheck_sources"],
)

dart_library(
    name = "showcase_typecheck",
    srcs = [":showcase_srcs"],
    required_libs = ["ui"],
    deps = [
        ":aether_flutter_stubs",
        "//deps/dart:flutter",
        "//deps/dart:flutter_svg",
        "//deps/dart:http",
        "//deps/dart:intl",
        "//deps/dart:material_ui",
        "//deps/dart:share_plus",
        "//deps/dart:webview_flutter",
    ],
)

# Stock pub.dev APIs the compiler lowers but no showcase uses, against the real packages.
_STOCK_APIS = [
    "stock_video_player",
    "stock_video_player_toggle",
]

genrule(
    name = "stock_api_srcs",
    srcs = ["//compilers/flutter:testdata/stock_apis/%s.dart" % s for s in _STOCK_APIS],
    outs = ["lib/stock_apis/%s.dart" % s for s in _STOCK_APIS],
    cmd = "$(location :flutter_typecheck_sources) screens $(RULEDIR)/lib/stock_apis '" +
          _SCREEN_IMPORT_MAP + "' $(SRCS)",
    tools = [":flutter_typecheck_sources"],
)

dart_library(
    name = "stock_api_typecheck",
    srcs = [":stock_api_srcs"],
    required_libs = ["ui"],
    deps = [
        "//deps/dart:material_ui",
        "//deps/dart:video_player",
    ],
)

build_test(
    name = "showcase_typecheck_test",
    targets = [
        ":aether_flutter_stubs",
        ":showcase_typecheck",
        ":stock_api_typecheck",
    ],
)
