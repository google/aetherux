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

"""Python rules, from rules_python.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

load("@rules_python//python:proto.bzl", _py_proto_library = "py_proto_library")
load("@rules_python//python:py_binary.bzl", _py_binary = "py_binary")
load("@rules_python//python:py_library.bzl", _py_library = "py_library")
load("@rules_python//python:py_test.bzl", _py_test = "py_test")

py_proto_library = _py_proto_library

def py_binary(name, type_checking = None, **kwargs):
    """`py_binary`.

    Args:
      name: The target name.
      type_checking: The monorepo's type checking setting, not used here.
      **kwargs: Passed to the rule.
    """
    _ = (type_checking,)  # Accepted for the monorepo signature; unused here.
    _py_binary(name = name, **kwargs)

def py_library(name, type_checking = None, **kwargs):
    """`py_library`.

    Args:
      name: The target name.
      type_checking: The monorepo's type checking setting, not used here.
      **kwargs: Passed to the rule.
    """
    _ = (type_checking,)  # Accepted for the monorepo signature; unused here.
    _py_library(name = name, **kwargs)

def py_test(name, type_checking = None, **kwargs):
    """`py_test`.

    Args:
      name: The target name.
      type_checking: The monorepo's type checking setting, not used here.
      **kwargs: Passed to the rule.
    """
    _ = (type_checking,)  # Accepted for the monorepo signature; unused here.
    _py_test(name = name, **kwargs)
