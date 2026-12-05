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

"""Build configuration constants.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols).
"""

# Whether this is the open-source build. Defaults that differ between the two
# (for example, where native view engines' web files come from) read this.
OPEN_SOURCE = True

# The allowlist label Starlark transitions name.
FUNCTION_TRANSITION_ALLOWLIST = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")

# The project's directory from the workspace root: where its files are in the
# runfiles and the source tree. The open-source repository is the project, so
# it is the root.
PROJECT_ROOT = ""

def project_path(path = ""):
    """`path` (relative to the project) from the workspace root.

    For runfiles paths and source-tree paths in BUILD files (environment
    variables, flags), which must not name the monorepo.

    Args:
      path: A path relative to the project's root; empty for the root itself.

    Returns:
      The path relative to the workspace root (`.` for the open-source root).
    """
    return path if path else "."
