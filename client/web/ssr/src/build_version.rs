// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// client/web/ssr/src/build_version.rs
// Build version metadata and magic marker bytes for dev-mode live reloading and wire validation.

pub const WORKSPACE_BUILD_ID: &str = "aether_dev_local_build_000000000";
pub const DEV_MAGIC_MARKER: [u8; 4] = [0xAE, 0x0B, 0x1D, 0x1D];

pub fn aether_build_version() -> &'static str {
    WORKSPACE_BUILD_ID
}
