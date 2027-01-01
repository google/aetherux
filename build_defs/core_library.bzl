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

"""The rules for Aether's core libraries, which build them for speed or size.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

load("@rules_rust//rust:defs.bzl", "rust_shared_library")
load("//build_defs:cc.bzl", "CcInfo")
load("//build_defs:config.bzl", "FUNCTION_TRANSITION_ALLOWLIST")

_OPTIMIZE_FOR = "//build_defs:optimize_for"
_COMPILATION_MODE = "//command_line_option:compilation_mode"
_EXTRA_RUSTC_FLAG = "@rules_rust//rust/settings:extra_rustc_flag"
_LTO = "@rules_rust//rust/settings:lto"

def _optimize_impl(settings, _attr):
    flags = settings[_EXTRA_RUSTC_FLAG]

    # Bazel's value for the compilation mode isn't a string.
    if str(settings[_COMPILATION_MODE]) != "opt":
        return {_EXTRA_RUSTC_FLAG: flags, _LTO: settings[_LTO]}

    # Later flags override earlier ones: .bazelrc turns debug assertions on,
    # which makes scripts about 1.5 times as slow.
    level = "3" if settings[_OPTIMIZE_FOR] == "speed" else "z"
    return {
        _EXTRA_RUSTC_FLAG: flags + ["-Copt-level=" + level, "-Cdebug-assertions=off"],
        _LTO: "fat",
    }

def _optimize_static_impl(settings, attr):
    # No link-time optimization: with it, static libraries hold bitcode, which
    # Xcode's linker may be too old to read.
    return {_EXTRA_RUSTC_FLAG: _optimize_impl(settings, attr)[_EXTRA_RUSTC_FLAG]}

_optimize_static = transition(
    implementation = _optimize_static_impl,
    inputs = [_OPTIMIZE_FOR, _COMPILATION_MODE, _EXTRA_RUSTC_FLAG, _LTO],
    outputs = [_EXTRA_RUSTC_FLAG],
)

_optimize = transition(
    implementation = _optimize_impl,
    inputs = [_OPTIMIZE_FOR, _COMPILATION_MODE, _EXTRA_RUSTC_FLAG, _LTO],
    outputs = [_EXTRA_RUSTC_FLAG, _LTO],
)

def _optimized_library_impl(ctx):
    library = ctx.file.library

    # The library is built with other settings, so in another directory.
    # Consumers expect it in this package's own output directory.
    out = ctx.actions.declare_file("lib{}.{}".format(ctx.label.name, library.extension))
    ctx.actions.symlink(output = out, target_file = library)
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

_optimized_library = rule(
    implementation = _optimized_library_impl,
    attrs = {
        "library": attr.label(
            allow_single_file = True,
            cfg = _optimize,
            mandatory = True,
        ),
        "_allowlist_function_transition": attr.label(default = FUNCTION_TRANSITION_ALLOWLIST),
    },
)

def rust_core_shared_library(name, tags = [], visibility = None, **kwargs):
    """A `rust_shared_library` optimized together with everything it links.

    `-c opt` builds the library's dependencies for
    `//build_defs:optimize_for` (`speed`, the default, or `size`), without debug
    assertions and with link-time optimization. Other compilation modes build
    them as usual.

    Args:
      name: The target name; the library is `lib<name>`.
      tags: Tags for the target.
      visibility: The target's visibility.
      **kwargs: Passed to `rust_shared_library`.
    """
    library = name + "_rs"
    rust_shared_library(
        name = library,
        tags = tags + ["manual"],
        visibility = ["//visibility:private"],
        **kwargs
    )
    _optimized_library(
        name = name,
        library = ":" + library,
        tags = tags,
        visibility = visibility,
    )

def _rust_core_static_library_impl(ctx):
    return [ctx.attr.library[0][CcInfo], ctx.attr.library[0][DefaultInfo]]

rust_core_static_library = rule(
    implementation = _rust_core_static_library_impl,
    doc = """A `rust_library` and its dependencies, optimized for speed or size.

    For self-contained archives. `-c opt` builds it for
    `//build_defs:optimize_for` (`speed`, the default, or `size`) without debug
    assertions; other compilation modes build it as usual. Don't link it next to
    `library` itself, or anything else that shares its dependencies: they're
    built twice, so their symbols would clash.""",
    attrs = {
        "library": attr.label(
            cfg = _optimize_static,
            mandatory = True,
            providers = [CcInfo],
        ),
        "_allowlist_function_transition": attr.label(default = FUNCTION_TRANSITION_ALLOWLIST),
    },
)
