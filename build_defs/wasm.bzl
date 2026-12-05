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

"""Size-optimized standalone WebAssembly modules from Rust libraries.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). The monorepo links `lib` with
Emscripten; here rules_rust compiles the library's sources (`**kwargs`)
directly as a `wasm32` shared library, which exports the crate's C ABI.
"""

load("@rules_rust//rust:defs.bzl", "rust_shared_library")

def _wasm_size_opt_transition_impl(_settings, _attr):
    # As the monorepo's rule: the module and every crate it links build in
    # `opt` mode, size-optimized, with one codegen unit, fat LTO, no unwinding
    # and no symbol names. The repository-wide `-Cdebug-assertions=on`
    # (.bazelrc) is dropped, as `opt` does in the monorepo.
    return {
        "//command_line_option:compilation_mode": "opt",
        "@rules_rust//rust/settings:codegen_units": 1,
        "@rules_rust//rust/settings:extra_rustc_flag": [],
        "@rules_rust//rust/settings:extra_rustc_flags": [
            "-Copt-level=z",
            "-Cpanic=abort",
            "-Cstrip=symbols",
        ],
        "@rules_rust//rust/settings:lto": "fat",
    }

_wasm_size_opt_transition = transition(
    implementation = _wasm_size_opt_transition_impl,
    inputs = [],
    outputs = [
        "//command_line_option:compilation_mode",
        "@rules_rust//rust/settings:codegen_units",
        "@rules_rust//rust/settings:extra_rustc_flag",
        "@rules_rust//rust/settings:extra_rustc_flags",
        "@rules_rust//rust/settings:lto",
    ],
)

def _copy_opt_wasm_impl(ctx):
    out = ctx.outputs.out
    ctx.actions.run_shell(
        inputs = [ctx.file.src],
        outputs = [out],
        command = 'cp "$1" "$2"',
        arguments = [ctx.file.src.path, out.path],
        mnemonic = "CopyOptWasm",
    )
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

_copy_opt_wasm = rule(
    implementation = _copy_opt_wasm_impl,
    attrs = {
        "out": attr.output(mandatory = True),
        "src": attr.label(
            allow_single_file = True,
            cfg = _wasm_size_opt_transition,
            mandatory = True,
        ),
    },
)

def rust_wasm_module(name, lib, exports, out, tags = [], visibility = None, rustc_flags = [], **kwargs):
    """Compiles a Rust library into a size-optimized WebAssembly module (`out`).

    Args:
      name: The target name.
      lib: The Rust library with the module's C ABI (the monorepo's input).
      exports: The C ABI functions the module exports, as `_<name>`; a
        `wasm32` shared library exports the crate's `extern "C"` functions.
      out: The `.wasm` file.
      tags: Tags for the targets.
      visibility: The target's visibility.
      rustc_flags: Extra rustc flags.
      **kwargs: The library's sources and settings (`srcs`, `deps`,
        `crate_features`, `edition`, `rustc_env`, ...).
    """
    _ = (lib, exports)  # Accepted for the monorepo signature; unused here.
    wasm_name = "_" + name + "_wasm32"
    rust_shared_library(
        name = wasm_name,
        crate_name = name.replace("-", "_"),
        platform = "@rules_rust//rust/platform:wasm32",
        rustc_flags = rustc_flags,
        tags = tags + ["manual"],
        visibility = ["//visibility:private"],
        **kwargs
    )
    _copy_opt_wasm(
        name = name,
        src = ":" + wasm_name,
        out = out,
        tags = tags,
        visibility = visibility,
    )
