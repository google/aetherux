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

use crate::state::ServerState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Canonical structured summary of compiler findings for a route or source file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RouteDiagnosticsSummary {
    pub status: String,
    pub source: String,
    pub file_path: String,
    pub route: String,
    pub has_error: bool,
    pub has_warnings: bool,
    pub total_findings: usize,
    pub diagnostics: Arc<[Value]>,
}

impl RouteDiagnosticsSummary {
    pub fn empty(file_path: &str, route: &str) -> Self {
        Self {
            status: "ok".to_string(),
            source: "none".to_string(),
            file_path: file_path.to_string(),
            route: route.to_string(),
            has_error: false,
            has_warnings: false,
            total_findings: 0,
            diagnostics: Arc::default(),
        }
    }

    pub fn new(source: &str, file_path: &str, route: &str, diagnostics: Arc<[Value]>) -> Self {
        let has_error = diagnostics.iter().any(|d| {
            d.get("severity").and_then(|s| s.as_str()).map_or(false, |s| {
                s.eq_ignore_ascii_case("error") || s.eq_ignore_ascii_case("fatal")
            })
        });
        let has_warnings = !has_error
            && diagnostics.iter().any(|d| {
                d.get("severity").and_then(|s| s.as_str()).map_or(false, |s| {
                    s.eq_ignore_ascii_case("warning") || s.eq_ignore_ascii_case("warn")
                })
            });
        let total = diagnostics.len();
        Self {
            status: "ok".to_string(),
            source: source.to_string(),
            file_path: file_path.to_string(),
            route: route.to_string(),
            has_error,
            has_warnings,
            total_findings: total,
            diagnostics,
        }
    }

    pub fn from_vec(source: &str, file_path: &str, route: &str, diags: Vec<Value>) -> Self {
        Self::new(source, file_path, route, diags.into())
    }
}

/// Normalizes any input path or route into `(clean_stem, canonical_route)`.
/// Handles variations like "src/jsx/09_todomvc.tsx", "/09_todomvc", "09_todomvc", etc.
pub fn normalize_route_and_stem(route_or_path: &str) -> (String, String) {
    let stripped = crate::config::strip_base_path(route_or_path);
    let clean = stripped.trim_start_matches('/').trim_start_matches("./");
    let after_src = if let Some(idx) = clean.find("src/") { &clean[idx + 4..] } else { clean };

    let mut stem = after_src;
    for ext in &[".tsx", ".kt", ".kts", ".swift", ".dart", ".md", ".html", ".htm", ".json", ".pb"] {
        if let Some(s) = stem.strip_suffix(ext) {
            stem = s;
            break;
        }
    }

    let canonical_route =
        if stem.starts_with('/') { stem.to_string() } else { format!("/{}", stem) };

    (stem.to_string(), canonical_route)
}

/// Reads companion diagnostics JSON from distribution directories.
/// Deduplicates filesystem searching across jit/mod.rs and workspace handlers.
pub fn read_companion_diagnostics_from_dist(
    dist_dirs: &[PathBuf],
    clean_stem: &str,
) -> Option<Arc<[Value]>> {
    let base_stem = clean_stem.trim_start_matches('/');
    let stem_no_jsx = base_stem.strip_prefix("jsx/").unwrap_or(base_stem);

    for dist_dir in dist_dirs {
        let candidates = [
            dist_dir.join(format!("{}.diagnostics.json", base_stem)),
            dist_dir.join(format!("{}.diagnostics.json", stem_no_jsx)),
            dist_dir.join("jsx").join(format!("{}.diagnostics.json", base_stem)),
            dist_dir.join("jsx").join(format!("{}.diagnostics.json", stem_no_jsx)),
        ];

        for cand in &candidates {
            if cand.exists() {
                if let Ok(content) = std::fs::read_to_string(cand) {
                    if let Ok(mut json_val) = serde_json::from_str::<Value>(&content) {
                        if let Some(Value::Array(arr)) =
                            json_val.get_mut("diagnostics").map(|v| std::mem::take(v))
                        {
                            return Some(arr.into());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Authoritative single implementation for resolving diagnostics across RAM (SCREEN_CACHE),
/// on-disk distribution sidecars, and local dev JIT cache.
pub fn resolve_route_diagnostics(
    state: &ServerState,
    route_or_path: &str,
) -> RouteDiagnosticsSummary {
    let (clean_stem, canonical_route) = normalize_route_and_stem(route_or_path);
    let stem_no_jsx = clean_stem.strip_prefix("jsx/").unwrap_or(&clean_stem);
    let route_no_jsx = format!("/{}", stem_no_jsx);

    // 1. Tier 1: Check In-Memory SCREEN_CACHE (Fastest & avoids async I/O race conditions)
    if let Ok(guard) = crate::jit::SCREEN_CACHE.read() {
        if let Some(ref cache) = *guard {
            let keys_to_check = [
                clean_stem.as_str(),
                canonical_route.as_str(),
                stem_no_jsx,
                route_no_jsx.as_str(),
                route_or_path,
            ];

            for k in &keys_to_check {
                if let Some(entry) = cache.get(*k) {
                    if !entry.diagnostics.is_empty() {
                        return RouteDiagnosticsSummary::new(
                            "memory_cache",
                            route_or_path,
                            &canonical_route,
                            Arc::clone(&entry.diagnostics),
                        );
                    } else {
                        return RouteDiagnosticsSummary::empty(route_or_path, &canonical_route);
                    }
                }
            }
        }
    }

    // 2. Tier 2: Check single canonical dist/*.diagnostics.json sidecar
    let paths = crate::config::server_paths();
    let dist_dirs = [paths.dist_dir.clone()];

    if let Some(diags) = read_companion_diagnostics_from_dist(&dist_dirs, &clean_stem) {
        return RouteDiagnosticsSummary::new(
            "dist_sidecar",
            route_or_path,
            &canonical_route,
            diags,
        );
    }

    // 3. Tier 3: Check .cache/aether JIT sidecar
    let cache_candidates = [
        paths.cache_dir.join(format!("{}.diagnostics.json", clean_stem)),
        paths.cache_dir.join(format!("{}.diagnostics.json", stem_no_jsx)),
    ];
    for cand in &cache_candidates {
        if cand.exists() {
            if let Ok(content) = std::fs::read_to_string(cand) {
                if let Ok(mut json_val) = serde_json::from_str::<Value>(&content) {
                    if let Some(Value::Array(arr)) =
                        json_val.get_mut("diagnostics").map(|v| std::mem::take(v))
                    {
                        return RouteDiagnosticsSummary::new(
                            "jit_cache",
                            route_or_path,
                            &canonical_route,
                            arr.into(),
                        );
                    }
                }
            }
        }
    }

    RouteDiagnosticsSummary::empty(route_or_path, &canonical_route)
}

/// Asynchronously deletes any companion diagnostics JSON files from disk for the given route or
/// stem. Uses tokio::spawn to ensure request handling returns immediately without waiting on I/O.
pub fn cleanup_stale_diagnostics_async(
    dist_dirs: Vec<PathBuf>,
    clean_stem: String,
    extra_paths: Vec<PathBuf>,
) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            let base_stem = clean_stem.trim_start_matches('/');
            let stem_no_jsx = base_stem.strip_prefix("jsx/").unwrap_or(base_stem);

            for dist_dir in dist_dirs {
                let candidates = [
                    dist_dir.join(format!("{}.diagnostics.json", base_stem)),
                    dist_dir.join(format!("{}.diagnostics.json", stem_no_jsx)),
                    dist_dir.join("jsx").join(format!("{}.diagnostics.json", base_stem)),
                    dist_dir.join("jsx").join(format!("{}.diagnostics.json", stem_no_jsx)),
                ];
                for cand in candidates {
                    if cand.exists() && crate::jit::is_path_writable(&cand) {
                        let _ = tokio::fs::remove_file(cand).await;
                    }
                }
            }

            for path in extra_paths {
                if path.exists() && crate::jit::is_path_writable(&path) {
                    let _ = tokio::fs::remove_file(path).await;
                }
            }
        });
    } else {
        std::thread::spawn(move || {
            let base_stem = clean_stem.trim_start_matches('/');
            let stem_no_jsx = base_stem.strip_prefix("jsx/").unwrap_or(base_stem);

            for dist_dir in dist_dirs {
                let candidates = [
                    dist_dir.join(format!("{}.diagnostics.json", base_stem)),
                    dist_dir.join(format!("{}.diagnostics.json", stem_no_jsx)),
                    dist_dir.join("jsx").join(format!("{}.diagnostics.json", base_stem)),
                    dist_dir.join("jsx").join(format!("{}.diagnostics.json", stem_no_jsx)),
                ];
                for cand in candidates {
                    if cand.exists() && crate::jit::is_path_writable(&cand) {
                        let _ = std::fs::remove_file(cand);
                    }
                }
            }

            for path in extra_paths {
                if path.exists() && crate::jit::is_path_writable(&path) {
                    let _ = std::fs::remove_file(path);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_route_and_stem() {
        assert_eq!(
            normalize_route_and_stem("src/jsx/09_todomvc.tsx"),
            ("jsx/09_todomvc".to_string(), "/jsx/09_todomvc".to_string())
        );
        assert_eq!(
            normalize_route_and_stem("/09_todomvc"),
            ("09_todomvc".to_string(), "/09_todomvc".to_string())
        );
        assert_eq!(
            normalize_route_and_stem("apps/aetherux/src/jsx/01_layout.tsx"),
            ("jsx/01_layout".to_string(), "/jsx/01_layout".to_string())
        );
        assert_eq!(
            normalize_route_and_stem("index.html"),
            ("index".to_string(), "/index".to_string())
        );
    }

    #[test]
    fn test_route_diagnostics_summary_severity_classification() {
        let error_diag = serde_json::json!({
            "code": "AE1040",
            "severity": "error",
            "message": "Action batch exceeds limit"
        });
        let warn_diag = serde_json::json!({
            "code": "AE1041",
            "severity": "warning",
            "message": "Sleep clamped"
        });
        let suggest_diag = serde_json::json!({
            "code": "AE1000",
            "severity": "suggestion",
            "message": "Consider Box"
        });

        // Error takes precedence
        let s1 = RouteDiagnosticsSummary::from_vec(
            "test",
            "09_todomvc.tsx",
            "/09_todomvc",
            vec![warn_diag.clone(), error_diag.clone()],
        );
        assert!(s1.has_error);
        assert!(!s1.has_warnings);
        assert_eq!(s1.total_findings, 2);

        // Warning only
        let s2 = RouteDiagnosticsSummary::from_vec(
            "test",
            "09_todomvc.tsx",
            "/09_todomvc",
            vec![suggest_diag.clone(), warn_diag.clone()],
        );
        assert!(!s2.has_error);
        assert!(s2.has_warnings);
        assert_eq!(s2.total_findings, 2);

        // Suggestions only
        let s3 = RouteDiagnosticsSummary::from_vec(
            "test",
            "09_todomvc.tsx",
            "/09_todomvc",
            vec![suggest_diag],
        );
        assert!(!s3.has_error);
        assert!(!s3.has_warnings);
        assert_eq!(s3.total_findings, 1);
    }

    #[test]
    fn test_read_companion_diagnostics_from_dist() {
        let temp_dir = std::env::temp_dir().join(format!(
            "aether_diag_test_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let jsx_dir = temp_dir.join("jsx");
        std::fs::create_dir_all(&jsx_dir).unwrap();

        let diag_file = jsx_dir.join("sample.diagnostics.json");
        std::fs::write(&diag_file, r#"{"diagnostics": [{"code": "AE1040", "severity": "error"}]}"#)
            .unwrap();

        let dist_dirs = vec![temp_dir.clone()];
        let found = read_companion_diagnostics_from_dist(&dist_dirs, "sample");
        assert!(found.is_some());
        assert_eq!(found.unwrap().len(), 1);

        // Also works when clean_stem starts with jsx/
        let found_jsx = read_companion_diagnostics_from_dist(&dist_dirs, "jsx/sample");
        assert!(found_jsx.is_some());
        assert_eq!(found_jsx.unwrap().len(), 1);

        // Non-existent returns None
        let not_found = read_companion_diagnostics_from_dist(&dist_dirs, "non_existent");
        assert!(not_found.is_none());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_cleanup_stale_diagnostics_async() {
        let temp_dir = std::env::temp_dir().join(format!(
            "aether_diag_clean_test_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let jsx_dir = temp_dir.join("jsx");
        std::fs::create_dir_all(&jsx_dir).unwrap();

        let diag_file = jsx_dir.join("test_route.diagnostics.json");
        std::fs::write(&diag_file, "{}").unwrap();
        assert!(diag_file.exists());

        cleanup_stale_diagnostics_async(
            vec![temp_dir.clone()],
            "test_route".to_string(),
            Vec::new(),
        );

        // Wait a brief moment for tokio background task
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!diag_file.exists());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
