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

exports_files(["src/binding_field.rs"])

# The single source of truth for lowering CSS-ish style key/value pairs
# (`backgroundColor: "#fff"`, `padding: 8px 16px`, ...) into the strongly typed
# `LayoutStyle` / `TextStyle` proto fields. Shared by the JSX compiler (inline
# `style={{}}` and `StyleSheet.create`), the CSS transcoder (`StyleClass.*_style`)
# and the mobile core (runtime state bindings), so every producer emits
# byte-identical typed output. Deliberately depends on nothing but the proto so
# the mobile core can link it without dragging in web assets.
rust_library(
    name = "aether_style_kv",
    srcs = [
        "src/apply.rs",
        "src/apply_values.rs",
        "src/binding_field.rs",
        "src/binding_phase.rs",
        "src/color.rs",
        "src/fixture_attrs.rs",
        "src/length.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
        "src/media.rs",
        "src/style_field.rs",
        "src/token_value.rs",
        "src/token_value_tests.rs",
        "src/gesture.rs",
        "src/transition.rs",
    ],
    edition = "2021",
    deps = [
        "//deps/rust:serde_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

rust_test(
    name = "aether_style_kv_test",
    srcs = [
        "src/apply.rs",
        "src/apply_values.rs",
        "src/binding_field.rs",
        "src/binding_phase.rs",
        "src/color.rs",
        "src/fixture_attrs.rs",
        "src/length.rs",
        "src/lib.rs",
        "src/lib_tests.rs",
        "src/media.rs",
        "src/style_field.rs",
        "src/token_value.rs",
        "src/token_value_tests.rs",
        "src/gesture.rs",
        "src/transition.rs",
    ],
    # `css_keyword_tables_match_proto` cross-checks the keyword tables against
    # the enum declarations in the proto source, and
    # `eslint_style_field_keys_cover_every_spec` the ESLint plugin's key list
    # against `STYLE_FIELD_SPECS`.
    compile_data = [
        "//protocol:layout.proto",
        "//tools/eslint-plugin-aether-ux/src/rules:style-reads.ts",
    ],
    edition = "2021",
    deps = [
        "//deps/rust:serde_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
    ],
)

# Production Rust sources, scanned by
# //conformance:custom_type_lint_test.
filegroup(
    name = "lint_sources",
    srcs = glob(["src/**/*.rs"]),
)
