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

"""Each package's authoring stubs (`<pkg>/dialects/`), for rules that must name their outputs.

A package's Flutter stub is the library screens import
(`package:aether_flutter/<library>.dart`); rules that copy stubs into one
directory (`compilers/flutter/typecheck:stub_srcs`) need the names up front.
`native_views:flutter_dialect_stubs` globs the same files, and
`native_views:dialect_stubs_test` checks the two agree.
"""

# Package directory -> Flutter library name (`<pkg>/dialects/<library>.dart`).
FLUTTER_DIALECT_LIBRARIES = {
    "d3-live": "d3_live",
    "lottie": "lottie",
    "maps": "native_map_view",
    "mermaid-live": "mermaid_live",
    "spatial-panel": "spatial_panel",
    "three-live": "three_live",
}
