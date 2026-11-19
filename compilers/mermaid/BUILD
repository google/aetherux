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

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# The Mermaid compiler moved to `chart_live/crates/mermaid-compiler` (Mermaid-Live). These
# aliases keep `compilers/md`, `compilers/jsx`, and other Aether callers on stable labels.
alias(
    name = "aether_mermaid_compiler",
    actual = "//chart_live/crates/mermaid-compiler:mermaid_live_compiler",
)

alias(
    name = "aether_mermaid_live",
    actual = "//chart_live/crates/mermaid-live:mermaid_live",
)
