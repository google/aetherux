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

load("//build_defs:license.bzl", "license")

licenses(["notice"])

package(
    default_applicable_licenses = [":license"],
    default_visibility = ["//visibility:public"],
)

license(
    name = "license",
    package_name = "aether_ux",
)

exports_files(
    [
        ".mcp.json",
        "LICENSE",
        "README.md",
        "defs.bzl",
        "llms.txt",
        # Staged as bin/aether by tools/package_distribution.py --flavor mcp.
        "packaging/npm/README.md",
        "packaging/npm/aether-mcp.js",
        "packaging/mcp/aether",
        # Read by //tools:run_web_runtime_test.
        "Cargo.toml",
        "settings.gradle.kts",
    ],
    visibility = ["//visibility:public"],
)

# Aggregate target for building all web TypeScript ES modules
filegroup(
    name = "compile_web_targets",
    srcs = [
        "//apps/aetherux:compile_ts_es_v3",
        "//client/web/runtime:compile_preview_runtime",
        "//server/studio:compile_studio_ts",
        "//server/studio:compile_studio_vendor",
    ],
)

filegroup(
    name = "oss_root_files",
    srcs = [
        ".bazelignore",
        ".bazelrc",
        ".bazelversion",
        ".dockerignore",
        ".mcp.json",
        "AGENTS.md",
        "BUILD",
        "CHANGELOG.md",
        "CODE_OF_CONDUCT.md",
        "CONTRIBUTING.md",
        "Dockerfile",
        "LICENSE",
        "MODULE.bazel",
        "Makefile",
        "README.md",
        "SECURITY.md",
        "WORKSPACE",
        "bin/aether",
        "build.gradle.kts",
        "defs.bzl",
        "glama.json",
        "gradle.properties",
        "install.sh",
        "llms.txt",
        "packaging/mcp/aether",
        "packaging/npm/README.md",
        "packaging/npm/aether-mcp.js",
        "server.json",
        "settings.gradle.kts",
        "smithery.yaml",
    ] + glob(
        [
            ".github/**",
            "docs/**",
            "gradle/**",
            # Optional so a checkout without the Gradle wrapper scripts
            # still builds.
            "gradlew",
            "gradlew.bat",
        ],
        allow_empty = True,
    ),
)
