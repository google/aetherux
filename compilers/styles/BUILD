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

# Read by `conformance:renderer_parity_test`, which credits the LayoutStyle and picture fields the
# linker folds for the native renderers.
exports_files([
    "src/link.rs",
    "src/picture.rs",
    "src/table_layout.rs",
])

filegroup(
    name = "oss_sources",
    srcs = glob([
        "src/**/*.rs",
        "tests/**/*.rs",
        "tools/**/*.rs",
    ]),
)

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# Compile-time style resolution (Aether v2): resolves every node's classes, tag,
# semantic flags and inline styles into one `ResolvedStyle` with real CSS
# cascade semantics, and interns the results into a `StyleTable`.
rust_library(
    name = "aether_styles",
    srcs = [
        "src/builtin.rs",
        "src/cascade.rs",
        "src/dump.rs",
        "src/inline_link.rs",
        "src/inputs.rs",
        "src/intent.rs",
        "src/lib.rs",
        "src/link.rs",
        "src/media.rs",
        "src/partition.rs",
        "src/picture.rs",
        "src/rules.rs",
        "src/table.rs",
        "src/table_layout.rs",
    ],
    edition = "2021",
    deps = [
        "@googleapis//google/api/expr/v1alpha1:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether_styles_test",
    size = "small",
    crate = ":aether_styles",
    edition = "2021",
)

# Equivalence diff against the v1 mobile cascade (frozen in
# `tests/legacy_cascade.rs`) over the route goldens.
rust_test(
    name = "aether_styles_equivalence_test",
    size = "medium",
    srcs = [
        "tests/equivalence_test.rs",
        "tests/legacy_cascade.rs",
    ],
    crate_root = "tests/equivalence_test.rs",
    data = [
        "testdata/payload_ledger.txt",
        "//apps/aetherux/src/styles:global.css",
        "//apps/aetherux/src/styles:theme.css",
        "//apps/aetherux/src/styles:theme.web.css",
        "//apps/templates/blank:template_sources",
        "//compilers/jsx:route_goldens",
    ],
    edition = "2021",
    deps = [
        ":aether_styles",
        "//client/core/ios:aether_client_core_shared",
        "//client/web/ssr:aether_web_ssr",
        "//protocol:layout_rust_proto",
        "@protobuf//rust:protobuf",
        "//protocol/wire:aether_wire",
        "@crate_index//:brotli",
    ],
)

# Links compiled screens with the app stylesheet the way the bundler does: the client tests mount
# the route goldens through it (`//compilers/jsx:route_goldens_native`).
rust_binary(
    name = "link_route_goldens",
    srcs = ["tools/link_route_goldens.rs"],
    edition = "2021",
    deps = [
        ":aether_styles",
        "//client/web/ssr:aether_web_ssr",
        "@protobuf//rust:protobuf",
    ],
)
