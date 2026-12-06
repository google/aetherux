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

"""Apple rules: Swift libraries and iOS and macOS tests, from rules_apple and rules_swift.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). Apple targets need Xcode, so they build
on macOS hosts and are skipped elsewhere (`APPLE_ONLY`).
"""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("@rules_apple//apple:ios.bzl", _ios_build_test = "ios_build_test", _ios_unit_test = "ios_unit_test")
load("@rules_apple//apple:macos.bzl", _macos_unit_test = "macos_unit_test")
load("@rules_swift//proto:swift_proto_library.bzl", _swift_proto_library = "swift_proto_library")
load("@rules_swift//swift:providers.bzl", "SwiftInfo")
load("@rules_swift//swift:swift_library.bzl", _swift_library = "swift_library")

# Apple targets build on macOS hosts only. (Their rules transition to Apple
# platforms, so the condition is on the host, not the target platform.)
APPLE_ONLY = [] if "@platforms//os:osx" in HOST_CONSTRAINTS else ["@platforms//:incompatible"]

def derive_module_name(package, name):
    """The default Swift module name of a target: `aether_ux_<package path>_<name>`.

    Module names follow packages (`/` and `-` as `_`), under the project's
    name. Libraries that sources import set `module_name`, the same in both
    builds; only targets nothing imports (tests) use the default.

    Args:
      package: The package of the target.
      name: The target name.

    Returns:
      The Swift module name.
    """
    path = package.replace("/", "_").replace("-", "_")
    return "aether_ux_" + (path + "_" if path else "") + name

def swift_library(name, module_name = None, **kwargs):
    """`swift_library`, for Apple platforms only.

    Args:
      name: The target name.
      module_name: The Swift module name; derived from the label by default.
      **kwargs: Passed to the rule.
    """
    _swift_library(
        name = name,
        module_name = module_name or derive_module_name(native.package_name(), name),
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )

# The Swift proto libraries of the protos each `proto_library` imports.
# rules_swift generates one module per `swift_proto_library` from its own
# protos and imports its `deps` (the monorepo's rule does this transitively), so
# a library of protos that import others depends on their Swift libraries.
# (Well-known types come from SwiftProtobuf.)
_SWIFT_PROTO_IMPORTS = {
    "//protocol:layout_proto": ["//protocol:expr_swift_proto"],
}

def swift_proto_library(name, deps, **kwargs):
    """`swift_proto_library` of the proto_library targets `deps`, for Apple platforms only.

    Args:
      name: The target name.
      deps: The proto_library targets.
      **kwargs: Passed to the rule.
    """
    protos = [native.package_relative_label(d) for d in deps]
    proto = Label(protos[0])
    swift_deps = []
    for p in protos:
        key = "//%s:%s" % (p.package, p.name)
        for dep in _SWIFT_PROTO_IMPORTS.get(key, []):
            if dep not in swift_deps:
                swift_deps.append(dep)
    _swift_proto_library(
        name = name,
        protos = deps,
        deps = swift_deps,
        module_name = derive_module_name(proto.package, proto.name),
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )

def ios_unit_test(name, runner = None, requires_booted_simulator = None, **kwargs):
    """`ios_unit_test`, on macOS hosts; rules_apple's default runner.

    Args:
      name: The target name.
      runner: The monorepo's test runner, not used here.
      requires_booted_simulator: The monorepo runner's opt-out of standalone
        (`simctl spawn -s`) mode, not used here: rules_apple's default runner
        always boots the simulator.
      **kwargs: Passed to the rule.
    """
    _ = (runner, requires_booted_simulator)  # Accepted for the monorepo signature; unused here.
    _ios_unit_test(
        name = name,
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )

def ios_build_test(name, **kwargs):
    """`ios_build_test`, on macOS hosts.

    Args:
      name: The target name.
      **kwargs: Passed to the rule.
    """
    _ios_build_test(
        name = name,
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )

def macos_unit_test(name, **kwargs):
    """`macos_unit_test`, on macOS hosts.

    Args:
      name: The target name.
      **kwargs: Passed to the rule.
    """
    _macos_unit_test(
        name = name,
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )

def _swift_module_reexports_impl(ctx):
    names = []
    for dep in ctx.attr.deps:
        for module in dep[SwiftInfo].direct_modules:
            if module.swift and module.name not in names:
                names.append(module.name)
    ctx.actions.write(ctx.outputs.out, "".join(["@_exported import %s\n" % name for name in names]))
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

_swift_module_reexports = rule(
    implementation = _swift_module_reexports_impl,
    attrs = {
        "deps": attr.label_list(providers = [SwiftInfo]),
        "out": attr.output(mandatory = True),
    },
)

def swift_module_reexports(name, **kwargs):
    """A Swift source file that re-exports (`@_exported import`) the Swift modules of `deps`.

    Args:
      name: The target name.
      **kwargs: `deps` (e.g. `swift_proto_library` targets) and `out` (the
        Swift source file), and common attributes.
    """
    _swift_module_reexports(
        name = name,
        target_compatible_with = APPLE_ONLY,
        **kwargs
    )
