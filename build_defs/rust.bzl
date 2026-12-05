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

"""Rust rules, from rules_rust.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

load("@rules_rust//rust:defs.bzl", _rust_binary = "rust_binary", _rust_common = "rust_common", _rust_library = "rust_library", _rust_shared_library = "rust_shared_library", _rust_test = "rust_test")
load("@rules_rust//rust:rust_common.bzl", _CrateInfo = "CrateInfo", _DepInfo = "DepInfo")

rust_binary = _rust_binary
rust_common = _rust_common
rust_library = _rust_library
rust_shared_library = _rust_shared_library
rust_test = _rust_test
CrateInfo = _CrateInfo
DepInfo = _DepInfo
