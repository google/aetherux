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

"""Where `@aether/mermaid-live` finds the Mermaid-Live engine (`chart_live/`).

This file is the only place in `native_views/` that names the `chart_live`
Bazel package, so moving `chart_live` to its own repository changes only
`MERMAID_LIVE_ROOT`.
"""

MERMAID_LIVE_ROOT = "//chart_live"

# `rules_swift` derives module names from the declaring package path with `/` and `-` mapped to `_`.
MERMAID_LIVE_IOS_MODULE_PREFIX = MERMAID_LIVE_ROOT.lstrip("/").replace("/", "_").replace("-", "_")

# Android / JVM shared library (`MermaidLiveNative` JNI + C ABI).
MERMAID_LIVE_JNI_SHARED = MERMAID_LIVE_ROOT + "/crates/mermaid-ffi:mermaid_live_jni"

# iOS / macOS C ABI header + Rust static archive (`include/mermaid_live.h`).
MERMAID_LIVE_IOS_C = MERMAID_LIVE_ROOT + "/crates/mermaid-ffi:mermaid_live_ffi_c"
MERMAID_LIVE_IOS_C_MODULE = MERMAID_LIVE_IOS_MODULE_PREFIX + "_crates_mermaid_ffi_mermaid_live_ffi_c"

# WebAssembly build (`mermaid_live.wasm`), staged for the sandboxed tier-3 web frame.
MERMAID_LIVE_WASM = MERMAID_LIVE_ROOT + "/crates/mermaid-ffi:mermaid_live_wasm"
