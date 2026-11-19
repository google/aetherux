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

"""Build definitions for AetherUX Kotlin compilers."""

def aether_bundle_compile(name, srcs, script_class_name = None, resolve_dir = None, deps = None, visibility = None):
    """Compiles an AetherUX Kotlin Layout file (.kt) into a pre-compiled binary Protobuf bundle (.pb) AOT.

    Args:
      name: Target name.
      srcs: Source files to compile.
      script_class_name: Optional Kotlin script class name (unused).
      resolve_dir: Optional source root directory for route resolution.
      deps: Optional extra library dependencies.
      visibility: Target visibility.
    """
    _ = script_class_name  # @unused
    _ = deps  # @unused

    main_src = srcs[0]
    pkg = native.package_name()
    default_resolve_dir = "/".join(pkg.split("/")[:-1]) if "/" in pkg else pkg
    effective_resolve_dir = resolve_dir if resolve_dir != None else default_resolve_dir

    native.genrule(
        name = name,
        srcs = srcs,
        outs = [name + ".pb"],
        cmd = "$(location //compilers/compose:kotlin_compiler) " +
              "$(location " + main_src + ") $@ --resolve-dir " + effective_resolve_dir,
        tools = ["//compilers/compose:kotlin_compiler"],
        visibility = visibility,
    )
