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

load("//build_defs:typescript.bzl", "disable_taze", "ts_library")

package(default_visibility = ["//tools/eslint-plugin-aether-ux:__subpackages__"])

# Dependencies are //deps aliases, which the dependency fixer doesn't resolve.
disable_taze(reason = "Depends on third-party typings through //deps aliases.")

exports_files(
    [
        "no-untranslated-a11y-attrs.ts",
        "prefer-format-number.ts",
    ],
    visibility = ["//tools:__pkg__"],
)

# `protocol/style_kv`'s test checks the bound-style key list against `STYLE_FIELD_SPECS`.
exports_files(
    ["style-reads.ts"],
    visibility = ["//protocol/style_kv:__pkg__"],
)

ts_library(
    name = "rules",
    srcs = [
        "no-state-prefix-in-keys.ts",
        "no-string-event-handlers.ts",
        "no-text-prop-on-text.ts",
        "no-theme-ternary-in-style.ts",
        "no-unresolvable-state-references.ts",
        "no-unsupported-globals.ts",
        "no-unsupported-react-apis.ts",
        "no-untranslated-a11y-attrs.ts",
        "no-use-media-in-style.ts",
        "prefer-aether-device-apis.ts",
        "prefer-canonical-lifecycle.ts",
        "prefer-format-number.ts",
        "prefer-native-commands.ts",
        "prefer-native-layout-components.ts",
        "prefer-unified-styling.ts",
        "restrict-aether-imports.ts",
        "style-reads.ts",
    ],
    deps = ["//deps/web:typescript_eslint_utils_typings"],
)
