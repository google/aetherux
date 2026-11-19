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

"""Build definitions for AetherUX SwiftUI compilers."""

def aether_swift_bundle_compile(name, srcs, resolve_dir = None, deps = None, visibility = None):
    """Compiles an AetherUX SwiftUI Layout file (.swift) into a pre-compiled binary Protobuf bundle (.pb) AOT.

    Args:
      name: Target name.
      srcs: Source files to compile (first file is the route entry).
      resolve_dir: Optional source root directory for route resolution.
      deps: Optional extra library dependencies.
      visibility: Target visibility.
    """
    _ = deps  # @unused

    route_stem = name[:-3] if name.endswith("_pb") else name
    expected = route_stem + ".swift"
    main_src = None
    for s in srcs:
        if s == expected or s.endswith("/" + expected):
            main_src = s
            break
    if main_src == None:
        for s in srcs:
            if s.endswith(".swift"):
                main_src = s
                break
    if main_src == None:
        main_src = srcs[0]
    pkg = native.package_name()
    default_resolve_dir = "/".join(pkg.split("/")[:-1]) if "/" in pkg else pkg
    effective_resolve_dir = resolve_dir if resolve_dir != None else default_resolve_dir

    native.genrule(
        name = name,
        srcs = srcs,
        outs = [name + ".pb"],
        cmd = "$(location //compilers/swiftui:swift_compiler) " +
              "$(location " + main_src + ") $@ --resolve-dir " + effective_resolve_dir,
        tools = ["//compilers/swiftui:swift_compiler"],
        visibility = visibility,
    )
