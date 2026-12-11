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

load("//build_defs:rust.bzl", "rust_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# Zero-dependency leaf crate providing deterministic FNV-1a (64-bit & 32-bit)
# hashing utilities shared across Aether compilers (`compilers/md`,
# `compilers/jsx`), `core`, `client/web/ssr`, `server`, and `tools`.
filegroup(
    name = "common_sources",
    srcs = [
        "src/app_policy.rs",
        "src/attributed.rs",
        "src/auth.rs",
        "src/base62.rs",
        "src/collapsing_header.rs",
        "src/constants.rs",
        "src/diagnostic.rs",
        "src/endpoints.rs",
        "src/http_errors.rs",
        "src/i18n_message.rs",
        "src/icons.rs",
        "src/icons_config.rs",
        "src/image_metadata.rs",
        "src/lib.rs",
        "src/locale_direction.rs",
        "src/mcp_config.rs",
        "src/media.rs",
        "src/notifications.rs",
        "src/number_format.rs",
        "src/offline.rs",
        "src/range_slider.rs",
        "src/relative_list_format.rs",
        "src/route.rs",
        "src/route_url.rs",
        "src/sheet_detents.rs",
        "src/gestures.rs",
        "src/spring.rs",
    ],
)

rust_library(
    name = "aether_common",
    srcs = [
        "src/app_policy.rs",
        "src/attributed.rs",
        "src/auth.rs",
        "src/base62.rs",
        "src/collapsing_header.rs",
        "src/constants.rs",
        "src/diagnostic.rs",
        "src/endpoints.rs",
        "src/http_errors.rs",
        "src/i18n_message.rs",
        "src/icons.rs",
        "src/icons_config.rs",
        "src/image_metadata.rs",
        "src/lib.rs",
        "src/locale_direction.rs",
        "src/mcp_config.rs",
        "src/media.rs",
        "src/notifications.rs",
        "src/number_format.rs",
        "src/offline.rs",
        "src/range_slider.rs",
        "src/relative_list_format.rs",
        "src/route.rs",
        "src/route_url.rs",
        "src/sheet_detents.rs",
        "src/gestures.rs",
        "src/spring.rs",
    ],
    # `icons.rs` embeds the shared icon table.
    compile_data = ["//core:styles/icons.json"],
    edition = "2021",
    deps = [
        "//deps/rust:icu_locale",
        "//deps/rust:icu_plurals",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:unicode-bidi",
    ],
)

rust_test(
    name = "aether_common_test",
    size = "small",
    # Endpoint resolution corpus shared with the Kotlin compiler
    # (`endpoints.rs`, `conformance_corpus`).
    compile_data = [
        "//conformance:testdata/auth_attachment_corpus.json",
        "//conformance:testdata/endpoint_resolution_corpus.json",
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/spring_vectors.json",
        "//tools:testing/testdata/attributed_run_vectors.json",
        "//tools:testing/testdata/route_url_vectors.json",
    ],
    crate = ":aether_common",
    edition = "2021",
    rustc_env = {
        "AUTH_ATTACHMENT_CORPUS_JSON": "$(execpath //conformance:testdata/auth_attachment_corpus.json)",
        "COLLAPSING_HEADER_VECTORS_JSON": "$(execpath //conformance:testdata/collapsing_header_vectors.json)",
        "ENDPOINT_RESOLUTION_CORPUS_JSON": "$(execpath //conformance:testdata/endpoint_resolution_corpus.json)",
        "GESTURE_VECTORS_JSON": "$(execpath //conformance:testdata/gesture_vectors.json)",
        "SHEET_DETENT_VECTORS_JSON": "$(execpath //conformance:testdata/sheet_detent_vectors.json)",
        "RANGE_SLIDER_VECTORS_JSON": "$(execpath //conformance:testdata/range_slider_vectors.json)",
        "SPRING_VECTORS_JSON": "$(execpath //conformance:testdata/spring_vectors.json)",
    },
)
