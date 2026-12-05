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

pub mod client_versions;
pub mod dart;
pub mod engine;
pub mod kotlin;
pub mod native_views;
pub mod swift;
pub mod web;

use aether_core::ActiveStudy;
use aether_md_compiler;
pub use aether_web_ssr::CompilerProfile;
use aether_web_ssr::ProtoParse as Parse;
use aether_web_ssr::ProtoSerialize;
use aether_web_ssr::{LayoutResponse, NodeType, UINode, UIScreen};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::aether_log;
use crate::css;
use crate::dynamic_state::{merge_experiments_to_state, prune_empty_json_fields};
use crate::state::{FileCacheEntry, ServerState};

pub fn ensure_style_assets_on_disk(_state: &ServerState, _css_content: &str, _css_hash: &str) {
    // No-op: Global styles are statically built once ahead-of-time by the bundler CLI.
}

pub fn hash_bytes(data: &[u8]) -> String {
    aether_common::fnv1a_32_hex(data)
}

pub struct HybridFileResolver {
    pub layouts_root: PathBuf,
    pub active_file_path: PathBuf,
    pub active_file_content: String,
    pub io_time_us: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub file_cache: std::sync::Arc<std::sync::RwLock<HashMap<PathBuf, FileCacheEntry>>>,
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut components = Vec::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !components.is_empty() {
                    components.pop();
                }
            }
            c => components.push(c),
        }
    }
    components.iter().collect()
}

impl aether_compiler::FileResolver for HybridFileResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        let start_io = std::time::Instant::now();
        let path_str = path.to_string_lossy();

        let req_path = path.to_path_buf();
        if req_path == self.active_file_path || path_str == self.active_file_path.to_string_lossy()
        {
            let io_duration = start_io.elapsed().as_micros() as u64;
            self.io_time_us.fetch_add(io_duration, std::sync::atomic::Ordering::SeqCst);
            return Ok(self.active_file_content.clone());
        }

        let canonical_target = if req_path.is_absolute() {
            normalize_path(&req_path)
        } else if path_str.starts_with("./") || path_str.starts_with("../") {
            let parent_dir = self.active_file_path.parent().unwrap_or(&self.layouts_root);
            normalize_path(&parent_dir.join(path))
        } else {
            let clean_rel = path_str.trim_start_matches('/');
            normalize_path(&self.layouts_root.join(clean_rel))
        };

        if canonical_target == self.active_file_path {
            let io_duration = start_io.elapsed().as_micros() as u64;
            self.io_time_us.fetch_add(io_duration, std::sync::atomic::Ordering::SeqCst);
            return Ok(self.active_file_content.clone());
        }

        let candidate_paths: Vec<PathBuf> = if canonical_target.extension().is_some() {
            vec![canonical_target.clone()]
        } else {
            vec![
                canonical_target.with_extension("tsx"),
                canonical_target.with_extension("ts"),
                canonical_target.with_extension("jsx"),
                canonical_target.with_extension("js"),
                canonical_target.join("index.tsx"),
                canonical_target.join("index.ts"),
            ]
        };

        // Pure in-memory file_cache resolution (Zero disk/FUSE I/O)
        if let Ok(cache) = self.file_cache.read() {
            for cand in &candidate_paths {
                if *cand == self.active_file_path {
                    let io_duration = start_io.elapsed().as_micros() as u64;
                    self.io_time_us.fetch_add(io_duration, std::sync::atomic::Ordering::SeqCst);
                    return Ok(self.active_file_content.clone());
                }
                if let Some(entry) = cache.get(cand) {
                    let io_duration = start_io.elapsed().as_micros() as u64;
                    self.io_time_us.fetch_add(io_duration, std::sync::atomic::Ordering::SeqCst);
                    return Ok(entry.content.clone());
                }
            }
        }

        let io_duration = start_io.elapsed().as_micros() as u64;
        self.io_time_us.fetch_add(io_duration, std::sync::atomic::Ordering::SeqCst);
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Failed to resolve import candidate for '{}'", canonical_target.display()),
        ))
    }
}

use std::sync::{OnceLock, RwLock};

pub mod a2ui;
pub mod aot_route;
mod debug_screen;
mod lfh;
mod resolve;
mod screen_cache;
#[cfg(test)]
#[path = "jit_tests.rs"]
mod tests;

pub use a2ui::is_a2ui_path;
pub use aot_route::is_aot_route_path;
pub use debug_screen::*;
pub use lfh::*;
pub use resolve::*;
pub use screen_cache::*;
