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

# Type-checks every Swift / Kotlin / Dart / JSX / TypeScript snippet in the
# site docs (all locales) against the real SDKs plus the Aether stubs. See
# `docs_snippets.py` for the hidden `<!-- snippet: ... -->` context comments.

load("//build_defs:android.bzl", "android_library")
load("//build_defs:apple.bzl", "ios_build_test", "swift_library")
load("//build_defs:dart.bzl", "dart_library", "dart_package", "dart_package_uri")
load("//build_defs:python.bzl", "py_binary", "py_test")
load("//build_defs:testing.bzl", "build_test")
load("//build_defs:typescript.bzl", "disable_taze", "ts_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:private"],
)

disable_taze(reason = "Generated snippet typecheck targets resolve against Aether ambient declarations.")

dart_package(sound_null_safety = True)

py_binary(
    name = "docs_snippets",
    srcs = ["docs_snippets.py"],
)

py_test(
    name = "docs_snippets_test",
    srcs = [
        "docs_snippets.py",
        "docs_snippets_test.py",
    ],
    main = "docs_snippets_test.py",
)

_DOCS = "//apps/aetherux:docs_markdown"

py_test(
    name = "docs_snippets_aether_test",
    srcs = [
        "docs_snippets.py",
        "docs_snippets_aether_test.py",
    ],
    data = [
        _DOCS,
        "//compilers/compose:kotlin_compiler",
        "//compilers/flutter:dartc",
        "//compilers/jsx:aether_compiler_cli",
        "//compilers/swiftui:swift_compiler",
    ],
    main = "docs_snippets_aether_test.py",
)

# Every translated page (es/, ja/, ar/, ...) keeps the English page's headings
# and code blocks.
py_test(
    name = "docs_locale_parity_test",
    srcs = ["docs_locale_parity_test.py"],
    data = [_DOCS],
)

# --- Compose -----------------------------------------------------------------

genrule(
    name = "kotlin_snippets",
    srcs = [_DOCS],
    outs = ["DocSnippets.kt"],
    cmd = "$(location :docs_snippets) kotlin $@ $(SRCS)",
    tools = [":docs_snippets"],
)

android_library(
    name = "kotlin_snippets_typecheck",
    srcs = [
        "AppCompatDelegateStandIn.kt",
        ":kotlin_snippets",
    ],
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//compilers/compose:aether_stubs",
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
        "//deps/java:androidx_core",
        "//deps/java:androidx_navigation_common",
        "//deps/java:androidx_navigation_compose",
        "//deps/java:androidx_navigation_runtime",
        "//deps/java:coil_compose",
    ],
)

# Host-app code (`<!-- snippet: host -->`) against the real Android runtime SDK.
genrule(
    name = "kotlin_host_snippets",
    srcs = [_DOCS],
    outs = ["DocHostSnippets.kt"],
    cmd = "$(location :docs_snippets) kotlin $@ --host $(SRCS)",
    tools = [":docs_snippets"],
)

android_library(
    name = "kotlin_host_snippets_typecheck",
    srcs = [":kotlin_host_snippets"],
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_activity_compose",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_unit",
    ],
)

# --- SwiftUI -----------------------------------------------------------------

genrule(
    name = "swift_snippets",
    srcs = [_DOCS],
    outs = ["DocSnippets.swift"],
    cmd = "$(location :docs_snippets) swift $@ $(SRCS)",
    tools = [":docs_snippets"],
)

swift_library(
    name = "swift_snippets_typecheck",
    srcs = [
        ":swift_snippets",
        "//apps/aetherux/src/swiftui:global_css_styles_swift",
        "//compilers/swiftui:aether_swift_dsl_srcs",
        "//compilers/swiftui:testdata/typecheck/ScreenMetadata.swift",
    ],
    tags = ["manual"],
    deps = [
        "//deps/apple:AVKit",
        "//deps/apple:Foundation",
        "//deps/apple:MapKit",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:UniformTypeIdentifiers",
        "//deps/apple:WebKit",
    ],
)

genrule(
    name = "swift_host_snippets",
    srcs = [_DOCS],
    outs = ["DocHostSnippets.swift"],
    cmd = "$(location :docs_snippets) swift $@ --host $(SRCS)",
    tools = [":docs_snippets"],
)

swift_library(
    name = "swift_host_snippets_typecheck",
    srcs = [":swift_host_snippets"],
    tags = ["manual"],
    deps = [
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/swiftui:aether_client_ios_sdk_lib",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:UserNotifications",
    ],
)

ios_build_test(
    name = "docs_swift_snippets_typecheck_test",
    minimum_os_version = "26.0",
    targets = [
        ":swift_host_snippets_typecheck",
        ":swift_snippets_typecheck",
    ],
)

# --- Flutter / Dart ----------------------------------------------------------

_DART_STUB_PKG = dart_package_uri("//compilers/flutter/typecheck")

_DART_SCREEN_IMPORT_MAP = ",".join([
    "package:flutter/material.dart=package:material_ui/material_ui.dart",
    "package:aether_flutter/=" + _DART_STUB_PKG + "/",
    "package:lottie/lottie.dart=" + _DART_STUB_PKG + "/lottie.dart",
    "package:mobile_scanner/mobile_scanner.dart=" + _DART_STUB_PKG + "/mobile_scanner.dart",
    "package:syncfusion_flutter_gauges/gauges.dart=" + _DART_STUB_PKG + "/syncfusion_flutter_gauges.dart",
    "package:two_dimensional_scrollables/two_dimensional_scrollables.dart=" + _DART_STUB_PKG + "/two_dimensional_scrollables.dart",
    "package:styled_text/styled_text.dart=" + _DART_STUB_PKG + "/styled_text.dart",
    "package:haptic_feedback/haptic_feedback.dart=" + _DART_STUB_PKG + "/haptic_feedback.dart",
    "package:easy_debounce/easy_debounce.dart=" + _DART_STUB_PKG + "/easy_debounce.dart",
    "package:easy_debounce/easy_throttle.dart=" + _DART_STUB_PKG + "/easy_debounce.dart",
    "package:flutter_gen/gen_l10n/app_localizations.dart=" + _DART_STUB_PKG + "/app_localizations.dart",
    "package:webview_flutter/webview_flutter.dart=package:webview_flutter/webview_flutter_latest.dart",
])

_DART_HOST_IMPORT_MAP = ",".join([
    "package:flutter/material.dart=package:material_ui/material_ui.dart",
    "package:aether_flutter/=" + dart_package_uri("//client/flutter/sdk") + "/",
])

genrule(
    name = "dart_snippets",
    srcs = [_DOCS],
    outs = ["lib/doc_snippets.dart"],
    cmd = "$(location :docs_snippets) dart $@ '--import_map=" +
          _DART_SCREEN_IMPORT_MAP + "' $(SRCS)",
    tools = [":docs_snippets"],
)

dart_library(
    name = "dart_snippets_typecheck",
    srcs = [":dart_snippets"],
    required_libs = ["ui"],
    deps = [
        "//compilers/flutter/typecheck:aether_flutter_stubs",
        "//deps/dart:flutter",
        "//deps/dart:flutter_svg",
        "//deps/dart:http",
        "//deps/dart:intl",
        "//deps/dart:material_ui",
        "//deps/dart:share_plus",
        "//deps/dart:url_launcher",
        "//deps/dart:webview_flutter",
    ],
)

genrule(
    name = "dart_host_snippets",
    srcs = [_DOCS],
    outs = ["lib/doc_host_snippets.dart"],
    cmd = "$(location :docs_snippets) dart $@ --host '--import_map=" +
          _DART_HOST_IMPORT_MAP + "' $(SRCS)",
    tools = [":docs_snippets"],
)

dart_library(
    name = "dart_host_snippets_typecheck",
    srcs = [":dart_host_snippets"],
    required_libs = ["ui"],
    deps = [
        "//client/flutter/sdk:aether_flutter",
        "//deps/dart:material_ui",
    ],
)

# --- JSX / TypeScript --------------------------------------------------------

genrule(
    name = "tsx_snippets",
    srcs = [_DOCS],
    outs = ["DocSnippets.tsx"],
    cmd = "$(location :docs_snippets) jsx $@ $(SRCS)",
    tools = [":docs_snippets"],
)

ts_library(
    name = "tsx_snippets_typecheck",
    srcs = [":tsx_snippets"],
    allow_unoptimized_namespaces = True,
    dts_generation_mode = "slow_isolated_declarations_incompatible",
    deps = ["//compilers/jsx/typecheck:aether_ts_typings"],
)

genrule(
    name = "ts_host_snippets",
    srcs = [_DOCS],
    outs = ["DocHostSnippets.tsx"],
    cmd = "$(location :docs_snippets) ts $@ --host " +
          "'--import_map=/_aether/scripts/aether.js=aether' $(SRCS)",
    tools = [":docs_snippets"],
)

ts_library(
    name = "ts_host_snippets_typecheck",
    srcs = [":ts_host_snippets"],
    allow_unoptimized_namespaces = True,
    dts_generation_mode = "slow_isolated_declarations_incompatible",
    deps = ["//compilers/jsx/typecheck:aether_ts_typings"],
)

build_test(
    name = "docs_snippets_typecheck_test",
    targets = [
        ":dart_host_snippets_typecheck",
        ":dart_snippets_typecheck",
        ":kotlin_host_snippets_typecheck",
        ":kotlin_snippets_typecheck",
        ":ts_host_snippets_typecheck",
        ":tsx_snippets_typecheck",
    ],
)
