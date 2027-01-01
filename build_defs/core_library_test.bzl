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

"""Tests that core libraries are optimized in `-c opt` builds, and only there."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

def _optimized_impl(ctx):
    env = analysistest.begin(ctx)
    action = analysistest.target_actions(env)[0]
    library = [f for f in action.inputs.to_list() if "aether_client_core_shared" in f.basename][0]

    # Other settings mean another output directory.
    asserts.equals(
        env,
        ctx.attr.optimized,
        library.root.path != analysistest.target_bin_dir_path(env),
    )
    return analysistest.end(env)

_ATTRS = {"optimized": attr.bool(mandatory = True)}
_MODE = "//command_line_option:compilation_mode"

_opt_test = analysistest.make(
    _optimized_impl,
    attrs = _ATTRS,
    config_settings = {_MODE: "opt"},
)
_fastbuild_test = analysistest.make(
    _optimized_impl,
    attrs = _ATTRS,
    config_settings = {_MODE: "fastbuild"},
)

def core_library_tests(name, library):
    """Tests that `-c opt` changes how `library` is built and `fastbuild` doesn't.

    Args:
      name: The test suite's name.
      library: A `rust_core_shared_library`, or an archive of a
        `rust_core_static_library`.
    """
    _opt_test(name = name + "_opt", optimized = True, target_under_test = library)
    _fastbuild_test(name = name + "_fastbuild", optimized = False, target_under_test = library)
    native.test_suite(name = name, tests = [name + "_opt", name + "_fastbuild"])
