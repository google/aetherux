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

//! Selects where the crate embeds the D3-Live JavaScript bundles from.
//!
//! A package published to crates.io carries them in `assets/` (the release
//! copies `packages/d3-live/dist/` there before `cargo publish`), so it sets
//! `d3_live_packaged`. A checkout of the repository reads them from the d3-live
//! npm package (`npm run build` in `packages/d3-live`).

use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(d3_live_packaged)");
    println!("cargo::rerun-if-changed=assets");
    if Path::new("assets/d3-live-engine.min.js").exists() {
        println!("cargo::rustc-cfg=d3_live_packaged");
    }
}
