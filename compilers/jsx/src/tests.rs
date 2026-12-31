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

//! End-to-end tests through the crate's public API: `compile_str` /
//! `compile` bytes parsed back as a screen and, where the web matters,
//! rendered through `aether_web_ssr`. This was `lib.rs`'s inline `mod
//! tests` until Stage 2.2; the root now holds the API and the module wiring
//! only. The compiler's own unit tests are under `lower/tests/`, and the
//! tests that run the CLI and the fixture corpus under `tests/`.
//!
//! The `#![cfg(test)]` opener is how `tests/ratchets_test.rs` and
//! `tests/catalog_test.rs` know that none of this file is production code.
#![cfg(test)]

use super::*;
use crate::lower::test_support::*;
use aether_web_ssr::constants::*;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

/// Renders compiled screen bytes through the web SSR the way a production
/// build does: a frozen production style registry, the default stylesheet
/// URL and an empty initial state.
fn ssr_artifacts(pb_bytes: &[u8], route: &str) -> aether_web_ssr::CanonicalLayoutArtifacts {
    ssr_artifacts_with(pb_bytes, route, aether_web_ssr::CompilationMode::Production, false)
}

/// [`ssr_artifacts`] with the compilation mode and development flag chosen
/// by the test.
fn ssr_artifacts_with(
    pb_bytes: &[u8],
    route: &str,
    mode: aether_web_ssr::CompilationMode,
    is_development: bool,
) -> aether_web_ssr::CanonicalLayoutArtifacts {
    let registry = aether_web_ssr::AtomicStyleRegistry::new(mode).freeze();
    aether_web_ssr::transcode_protobuf_direct_single_pass(
        pb_bytes,
        route,
        "/_aether/styles/aether.css",
        "testhash",
        "{}",
        is_development,
        &registry,
    )
    .expect("SSR transcode failed")
}

// The tests, by what they exercise (Stage 2.2).
mod actions;
mod attrs;
mod components;
mod dialects;
mod elements;
mod entry;
mod fix;
mod forms;
mod hooks;
mod libraries;
mod prerender;
mod top_level;
