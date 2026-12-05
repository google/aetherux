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

//! Mermaid playground links (`#code=z:...`); the encoding lives in [`chart_live_share::link`].

pub use chart_live_share::link::{
    decode_base64url, decode_code_param, encode_base64, encode_base64url, encode_code_param, Link,
    MAX_QR_URL_LEN,
};

/// Where `mermaid-live link` points by default.
pub const DEFAULT_PLAYGROUND_URL: &str = "https://google.github.io/chart-live/mermaid/";

/// Builds the playground link for `code` under `base` (any existing fragment is replaced).
pub fn build_link(code: &str, base: &str) -> Link {
    chart_live_share::build_fragment_link(base, "code", code)
}
