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

"""Protocol buffer rules, from protobuf, with the upb Rust kernel.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). The upb kernel is protobuf's default
Rust kernel here (bazel/patches/protobuf_rust_upb_kernel_default.patch), so
the Rust runtime and protos need none of the monorepo's workarounds: the
runtime is protobuf's `protobuf` crate, and Rust protos are plain
`rust_proto_library` targets.
"""

load("@protobuf//bazel:cc_proto_library.bzl", _cc_proto_library = "cc_proto_library")
load("@protobuf//bazel:proto_library.bzl", _proto_library = "proto_library")
load("@protobuf//bazel:upb_c_proto_library.bzl", _upb_c_proto_library = "upb_c_proto_library")
load("@protobuf//bazel/common:proto_common.bzl", _proto_common = "proto_common")
load("@protobuf//rust:defs.bzl", _rust_proto_library = "rust_proto_library")

_PROTOBUF_RUST = "@protobuf//rust:protobuf"

proto_common = _proto_common
cc_proto_library = _cc_proto_library
rust_proto_library = _rust_proto_library
upb_c_proto_library = _upb_c_proto_library

# protobuf keeps its minitable rule private; `upb_c_proto_library` provides the
# same mini tables (its aspect requires the minitable aspect), plus the upb C
# accessors.
upb_minitable_proto_library = _upb_c_proto_library

def proto_library(name, has_services = None, **kwargs):
    """`proto_library`.

    Args:
      name: The target name.
      has_services: The monorepo's, and not needed here.
      **kwargs: Passed to the rule.
    """
    _ = (has_services,)  # Accepted for the monorepo signature; unused here.
    _proto_library(name = name, **kwargs)

def aether_protobuf_runtime(name, toolchain = None, is_apple = None, **kwargs):
    """The protobuf Rust runtime, as the crate `protobuf`.

    Args:
      name: The target name.
      toolchain: The monorepo's Rust proto toolchain, not needed here.
      is_apple: The monorepo's, and not needed here.
      **kwargs: Passed to the alias.
    """
    _ = (toolchain, is_apple)  # Accepted for the monorepo signature; unused here.
    native.alias(name = name, actual = _PROTOBUF_RUST, **kwargs)

def aether_upb_rust_proto(name, dep, is_apple = None, **kwargs):
    """The Rust protos `dep`.

    Args:
      name: The target name.
      dep: The rust_proto_library.
      is_apple: The monorepo's, and not needed here.
      **kwargs: Passed to the alias.
    """
    _ = (is_apple,)  # Accepted for the monorepo signature; unused here.
    native.alias(name = name, actual = dep, **kwargs)

def rust_upb_proto_runtime(name, **kwargs):
    """The protobuf Rust runtime (upb kernel), as the crate `protobuf`.

    Args:
      name: The target name.
      **kwargs: Passed to the alias.
    """
    aether_protobuf_runtime(name = name, **kwargs)

def rust_upb_proto_library(name, deps, **kwargs):
    """Rust protos (upb kernel) for `deps`, as the crate `name`.

    Args:
      name: The target name, ending in `_rust_proto`.
      deps: The proto_library targets.
      **kwargs: Passed to the rule.
    """
    _rust_proto_library(name = name, deps = deps, **kwargs)

def rust_upb_proto_alias(name, actual, **kwargs):
    """`actual` (a rust_proto_library elsewhere) under the name `name`.

    Args:
      name: The target name.
      actual: The rust_proto_library.
      **kwargs: Passed to the alias.
    """
    aether_upb_rust_proto(name = name, dep = actual, **kwargs)
