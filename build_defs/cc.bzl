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

"""C, C++, and Objective-C rules, from rules_cc.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

load("@rules_cc//cc:cc_binary.bzl", _cc_binary = "cc_binary")
load("@rules_cc//cc:cc_library.bzl", _cc_library = "cc_library")
load("@rules_cc//cc:find_cc_toolchain.bzl", _find_cc_toolchain = "find_cc_toolchain", _use_cc_toolchain = "use_cc_toolchain")
load("@rules_cc//cc:objc_library.bzl", _objc_library = "objc_library")
load("@rules_cc//cc/common:cc_info.bzl", _CcInfo = "CcInfo")
load(":apple.bzl", "APPLE_ONLY")

cc_binary = _cc_binary
cc_library = _cc_library
find_cc_toolchain = _find_cc_toolchain
use_cc_toolchain = _use_cc_toolchain
CcInfo = _CcInfo

def objc_library(name, target_compatible_with = None, **kwargs):
    """`objc_library`, for Apple platforms only (on macOS hosts).

    Args:
      name: The target name.
      target_compatible_with: Constraints; Apple hosts by default.
      **kwargs: Passed to the rule.
    """
    _objc_library(
        name = name,
        target_compatible_with = target_compatible_with or APPLE_ONLY,
        **kwargs
    )
