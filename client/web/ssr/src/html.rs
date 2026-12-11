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

//! High-Performance Single-Pass Transcoder for AetherUX.
//! Unifies Suspense partitioning, Atomic CSS decomposition, HTML rendering,
//! LFH hashing, and reactive expression manifest extraction into an optimized pipeline.
//!
//! Crate-private: callers use the re-exports at the crate root (`aether_web_ssr::X`).
//!
//! - `entry`: the `transcode_*` entry points; one render is one [`visitor`] pass over the screen
//!   (`tests::render_visits_each_node_once`).
//! - `visitor`: `SinglePassVisitor`. Per node: `harvest_requirements`, then a special container
//!   (`try_emit_special_container`, `emit_each`), or `build_frame` (the generic element prologue,
//!   as a `NodeFrame`) and one emitter per kind (`visitor/components/`). Large emitters and the
//!   frame are never inlined, so the recursive frame holds only the dispatcher's locals.
//! - Script generation: `actions`, `commands`, `manifest_js`, `route_scripts`.
//! - Styling and text: `node_style`, `transitions`, `text_runs`, `text_attributed`, `text_rich`,
//!   `icon`, `svg`.
//! - Row templates and repeater probes: `row_template`, `repeater_probe`.
//! - Leaf helpers: `attrs`, `tags`, `values`, `proto_util`; pre-passes `prepass`, `lfh`.

pub(crate) mod actions;
pub(crate) mod agent_tools;
mod attrs;
mod catalog_icon_paths;
pub(crate) mod commands;
pub(crate) mod entry;
pub(crate) mod gestures;
pub(crate) mod icon;
mod lfh;
mod loops;
mod manifest_js;
pub(crate) mod mcp_apps;
mod node_style;
pub(crate) mod prepass;
pub(crate) mod proto_util;
mod repeater_probe;
pub(crate) mod route_scripts;
pub(crate) mod row_template;
pub(crate) mod scroll_timeline;
mod svg;
pub(crate) mod tags;
mod text_attributed;
mod text_rich;
mod text_runs;
mod transitions;
pub(crate) mod values;
mod visitor;

#[cfg(test)]
mod tests;
