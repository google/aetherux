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

//! Sharing helpers for the chart-live command lines: playground links that carry the source in
//! the URL fragment, and QR codes for them. No dependencies beyond `miniz_oxide`.

#![forbid(unsafe_code)]

pub mod link;
pub mod qr;

pub use link::{build_fragment_link, decode_code_param, encode_base64, encode_code_param, Link};
pub use qr::QrCode;
