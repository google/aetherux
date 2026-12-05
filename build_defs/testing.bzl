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

"""Build and Starlark tests, from bazel_skylib.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

load("@bazel_skylib//:bzl_library.bzl", _bzl_library = "bzl_library")
load("@bazel_skylib//rules:build_test.bzl", _build_test = "build_test")

build_test = _build_test

def bzl_library(name, parse_tests = None, **kwargs):
    """`bzl_library`.

    Args:
      name: The target name.
      parse_tests: The monorepo's, and not needed here.
      **kwargs: Passed to the rule.
    """
    _ = (parse_tests,)  # Accepted for the monorepo signature; unused here.
    _bzl_library(name = name, **kwargs)
