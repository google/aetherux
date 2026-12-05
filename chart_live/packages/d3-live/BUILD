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

load("//deps:d3_live.bzl", "d3_live_bundles")

licenses(["notice"])

package(
    default_applicable_licenses = ["//chart_live:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "THIRD_PARTY_NOTICES",
    "conformance/allowlist.json",
    "conformance/cases.json",
    "conformance/d3-v7-surface.json",
    "conformance/goldens.json",
    "conformance/probe.js",
    "d3-live.d.ts",
    "element.d.ts",
    "engine-requirements.json",
    "package.json",
])

d3_live_bundles()
