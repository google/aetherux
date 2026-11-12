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

//! CSS media queries (`useMedia(query)`) as CEL over `sys.*`. The parser, the
//! fallback lowering and the state key live in `aether_style_kv::media`, shared
//! with CSS `@media` blocks and the style linker, so a query means the same thing
//! and registers the same `sys.media.<hash>` key wherever it is written.

pub use aether_style_kv::media::{compile_media_query, media_query_state_key, CompiledMediaQuery};
