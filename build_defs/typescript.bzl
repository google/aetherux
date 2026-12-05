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

"""TypeScript rules: sources as file groups.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). The open-source build type-checks
TypeScript with `tsc` (see .github/workflows/ci.yml); these targets collect
the sources so dependents build.
"""

def ts_library(name, srcs = [], deps = [], data = [], testonly = None, visibility = None, tags = None, **_kwargs):
    """A TypeScript library's sources.

    Args:
      name: The target name.
      srcs: TypeScript sources.
      deps: Libraries the sources use.
      data: Runtime files.
      testonly: Whether only tests may use it.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Compiler settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = srcs + deps + data,
        testonly = testonly,
        visibility = visibility,
        tags = tags,
    )

def ts_declaration(name, srcs = [], deps = [], testonly = None, visibility = None, tags = None, **_kwargs):
    """TypeScript declarations (`.d.ts`).

    Args:
      name: The target name.
      srcs: Declaration files.
      deps: Libraries the declarations use.
      testonly: Whether only tests may use it.
      visibility: The target's visibility.
      tags: Tags for the target.
      **_kwargs: Compiler settings, not used here.
    """
    native.filegroup(
        name = name,
        srcs = srcs + deps,
        testonly = testonly,
        visibility = visibility,
        tags = tags,
    )

def disable_taze(**_kwargs):
    """The monorepo's BUILD file generator setting; nothing to do here."""
    pass
