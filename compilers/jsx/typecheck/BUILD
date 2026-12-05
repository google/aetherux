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

# Type-checks the JSX showcase (`apps/aetherux/src/jsx` and app entry screens)
# and provides `aether_ts_typings` for documentation snippet type-checking
# (`apps/aetherux/docs_typecheck`) using the real TypeScript compiler (`tsc`).

load("//build_defs:testing.bzl", "build_test")
load("//build_defs:typescript.bzl", "disable_taze", "ts_declaration", "ts_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//:__subpackages__"],
)

disable_taze(reason = "Aether JSX/TS type-check targets resolve modules against ambient Aether declarations.")

filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "jsx_factory_shim.d.ts",
        "local_native_view_smoke.tsx",
    ],
)

genrule(
    name = "staged_aether_dts",
    srcs = ["//client/web/runtime:aether.d.ts"],
    outs = ["staged_aether.d.ts"],
    cmd = "cp $< $@",
)

genrule(
    name = "staged_ambient_dts",
    srcs = ["//client/web/runtime:ambient.d.ts"],
    outs = ["staged_ambient.d.ts"],
    cmd = "cp $< $@",
)

genrule(
    name = "generated_native_views_dts",
    srcs = [
        "//apps/aetherux:aether_app_config.json",
        "//apps/aetherux:corpus_sources",
        "//native_views:README.md",
        "//native_views:packages",
    ],
    outs = ["generated_native_views.d.ts"],
    cmd = "$(location //tools:native_view_stager) " +
          "declarations --all-first-party " +
          "--first-party $$(dirname $(location //native_views:README.md)) " +
          "--app $$(dirname $(location //apps/aetherux:aether_app_config.json)) " +
          "--out $@",
    tools = ["//tools:native_view_stager"],
)

ts_declaration(
    name = "aether_ts_typings",
    srcs = [
        "jsx_factory_shim.d.ts",
        ":generated_native_views_dts",
        ":staged_aether_dts",
        ":staged_ambient_dts",
    ],
    generate_externs = False,
)

_JSX_SHOWCASE = [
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
    "TutorialHeader",
    "lazy_feed_item",
    "rtl_layout_parity",
    "style_effects_parity",
]

_APP_SCREENS = [
    "debug",
    "dev_menu",
    "error",
    "index",
    "native_views/CustomCard/fallback",
]

genrule(
    name = "showcase_jsx_srcs",
    srcs = ["//apps/aetherux/src/jsx:%s.tsx" % s for s in _JSX_SHOWCASE],
    outs = ["showcase/jsx/%s.tsx" % s for s in _JSX_SHOWCASE],
    cmd = "mkdir -p $(RULEDIR)/showcase/jsx && cp $(SRCS) $(RULEDIR)/showcase/jsx/",
)

[
    genrule(
        name = "app_screen_%s_src" % s.replace("/", "_"),
        srcs = ["//apps/aetherux:src/%s.tsx" % s],
        outs = ["showcase/%s.tsx" % s],
        cmd = "mkdir -p $$(dirname $@) && cp $< $@",
    )
    for s in _APP_SCREENS
]

genrule(
    name = "staged_custom_card_dts",
    srcs = ["//apps/aetherux:src/native_views/CustomCard/index.d.ts"],
    outs = ["showcase/native_views/CustomCard/index.d.ts"],
    cmd = "mkdir -p $$(dirname $@) && cp $< $@",
)

genrule(
    name = "staged_local_native_view_smoke",
    srcs = ["local_native_view_smoke.tsx"],
    outs = ["showcase/jsx/_local_native_view_smoke.tsx"],
    cmd = "mkdir -p $$(dirname $@) && cp $< $@",
)

ts_library(
    name = "showcase_typecheck",
    srcs = [
        ":showcase_jsx_srcs",
        ":staged_custom_card_dts",
        ":staged_local_native_view_smoke",
    ] + [
        ":app_screen_%s_src" % s.replace("/", "_")
        for s in _APP_SCREENS
    ],
    dts_generation_mode = "slow_isolated_declarations_incompatible",
    deps = [":aether_ts_typings"],
)

build_test(
    name = "showcase_typecheck_test",
    targets = [
        ":aether_ts_typings",
        ":showcase_typecheck",
    ],
)
