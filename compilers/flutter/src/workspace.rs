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

//! Workspace symbol indexer and `FileResolver` bridge for `aether_flutter_compiler`.
//! Indexes shared `.dart` modules (`global.dart`, `tutorial_header.dart`,
//! `lazy_feed_item.dart`, `components/*.dart`) and resolves virtual `.tsx`
//! lowered modules alongside real disk assets (`tokens.json`, `locales/*.json`,
//! `.mock.json`).

use crate::ast::DartFile;
use crate::diag::DartDiagnosticSink;
use crate::parser::parse_source_file;
use crate::syntax::SourceFile;
use aether_compiler::{DiskFileResolver, FileResolver};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Indexed metadata for a workspace `.dart` directory (`src/flutter` or `src/`).
#[derive(Clone, Debug, Default)]
pub struct DartWorkspace {
    pub resolve_dir: Option<PathBuf>,
    /// Parsed helper/component `.dart` files keyed by relative filename
    /// (`tutorial_header.dart`, `components/greeting_card.dart`).
    pub modules: BTreeMap<String, DartFile>,
    /// Disk path and authored `.dart` source text for each entry in [`Self::modules`].
    pub module_sources: BTreeMap<String, (PathBuf, String)>,
    /// `ui://...` URIs declared via `@McpApp` / `@McpAppMeta` / `const mcpApp` in sibling `.dart`
    /// screens.
    pub known_mcp_app_uris: HashSet<String>,
    /// App `icons` configuration (`material` & `custom`).
    pub icons_config: aether_common::icons_config::IconsConfig,
}

impl DartWorkspace {
    pub fn from_entry(entry_path: &Path, resolve_dir: Option<&Path>) -> Self {
        let mut ws = Self { resolve_dir: resolve_dir.map(Path::to_path_buf), ..Default::default() };

        if let Some(parent) = entry_path.parent() {
            // Discover relative `.dart` imports from the entry file plus any sibling `global.dart`
            let mut rel_imports = vec!["global.dart".to_string()];
            if let Ok(entry_src) = std::fs::read_to_string(entry_path) {
                let mut sink = DartDiagnosticSink::new();
                let entry_file = SourceFile::new(entry_src);
                let entry_ast = parse_source_file(&entry_file, "entry.dart", &mut sink);
                for imp in &entry_ast.imports {
                    if !imp.uri.starts_with("package:")
                        && !imp.uri.starts_with("dart:")
                        && imp.uri.ends_with(".dart")
                    {
                        let norm = imp.uri.trim_start_matches("./").to_string();
                        if !rel_imports.contains(&norm) {
                            rel_imports.push(norm);
                        }
                    }
                }
            }

            let mut idx = 0usize;
            while idx < rel_imports.len() {
                let rel_mod = rel_imports[idx].clone();
                idx += 1;
                let mod_path = parent.join(&rel_mod);
                if mod_path == entry_path || ws.modules.contains_key(&rel_mod) {
                    continue;
                }
                if let Ok(raw_src) = std::fs::read_to_string(&mod_path) {
                    let file = crate::idioms::desugar_idiomatic_flutter_file(
                        &raw_src,
                        &crate::idioms::IdiomContext::for_entry(&mod_path, resolve_dir),
                    );
                    let mut sink = DartDiagnosticSink::new();
                    let parsed = {
                        let _expr_scope = crate::idioms::exprs::ExprScope::begin_file(&file);
                        parse_source_file(&file, &rel_mod, &mut sink)
                    };
                    // Also transitively index relative `.dart` imports of imported components
                    let mod_parent = Path::new(&rel_mod).parent().unwrap_or_else(|| Path::new(""));
                    for sub_imp in &parsed.imports {
                        if !sub_imp.uri.starts_with("package:")
                            && !sub_imp.uri.starts_with("dart:")
                            && sub_imp.uri.ends_with(".dart")
                        {
                            let joined = mod_parent.join(sub_imp.uri.trim_start_matches("./"));
                            let norm =
                                joined.to_string_lossy().trim_start_matches("./").to_string();
                            if !rel_imports.contains(&norm) {
                                rel_imports.push(norm);
                            }
                        }
                    }
                    ws.module_sources.insert(rel_mod.clone(), (mod_path, raw_src));
                    ws.modules.insert(rel_mod, parsed);
                }
            }
            discover_dart_mcp_app_uris(parent, &mut ws.known_mcp_app_uris);
        }
        if let Some(res_dir) = resolve_dir {
            discover_dart_mcp_app_uris(res_dir, &mut ws.known_mcp_app_uris);
        }
        ws
    }
}

/// Scans `.dart` files in `dir` for `@McpApp(uri: 'ui://...')`, `@McpAppMeta(uri: 'ui://...')`,
/// or `const mcpApp = ...` declarations and adds their URIs to `out`.
pub fn discover_dart_mcp_app_uris(dir: &Path, out: &mut HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("dart") {
            if let Ok(src) = std::fs::read_to_string(&p) {
                extract_mcp_app_uris_from_dart_source(&src, out);
            }
        }
    }
}

pub fn extract_mcp_app_uris_from_dart_source(src: &str, out: &mut HashSet<String>) {
    if !src.contains("@McpApp") && !src.contains("mcpApp") {
        return;
    }
    for marker in ["ui://"] {
        let mut rest = src;
        while let Some(idx) = rest.find(marker) {
            let slice = &rest[idx..];
            let end = slice
                .find(|c: char| c == '\'' || c == '"' || c.is_whitespace() || c == ')' || c == ',')
                .unwrap_or(slice.len());
            if end > "ui://".len() {
                out.insert(slice[..end].to_string());
            }
            rest = &slice[end..];
        }
    }
}

/// Virtual overlay `FileResolver` that serves lowered `.tsx` strings for `.dart`
/// routes and components while delegating CSS, JSON, and asset reads to disk.
/// Strictly forbids reading any `.tsx` or `.jsx` file from disk.
pub struct VirtualTsxResolver {
    virtual_files: HashMap<PathBuf, String>,
    known_mcp_app_uris: HashSet<String>,
    icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl VirtualTsxResolver {
    pub fn new(virtual_files: HashMap<PathBuf, String>) -> Self {
        Self { virtual_files, known_mcp_app_uris: HashSet::new(), icons_config: None }
    }

    pub fn with_known_mcp_app_uris(
        virtual_files: HashMap<PathBuf, String>,
        known_mcp_app_uris: HashSet<String>,
    ) -> Self {
        Self { virtual_files, known_mcp_app_uris, icons_config: None }
    }

    pub fn with_icons_config(
        mut self,
        icons_config: aether_common::icons_config::IconsConfig,
    ) -> Self {
        self.icons_config = Some(icons_config);
        self
    }
}

impl FileResolver for VirtualTsxResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        if let Some(content) = self.virtual_files.get(path) {
            return Ok(content.clone());
        }
        if matches!(path.extension().and_then(|e| e.to_str()), Some("tsx" | "jsx")) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "VirtualTsxResolver forbids reading disk .tsx/.jsx file: {}",
                    path.display()
                ),
            ));
        }
        DiskFileResolver.read_to_string(path)
    }

    fn is_known_mcp_app_uri(&self, uri: &str) -> bool {
        self.known_mcp_app_uris.contains(uri)
    }

    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        self.icons_config.as_ref()
    }
}
