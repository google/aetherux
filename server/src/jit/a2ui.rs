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

//! A2UI routes: `src/<route>.a2ui.json` / `.a2ui.jsonl` files are one more
//! layout source, like `.tsx`, `.kt` and `.md`. The bundler precompiles them
//! to `dist/<route>.pb` (served by tier 2); in development, tier 3 compiles
//! them here with `aether_a2ui_compiler`.

use super::*;

/// The resolver's extension tag for A2UI sources (`RouteFileMatch`).
pub const A2UI_EXTENSION_TAG: &str = "a2ui";

/// Whether `path` is an A2UI route source (`*.a2ui.json` / `*.a2ui.jsonl`).
pub fn is_a2ui_path(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(aether_a2ui_compiler::is_a2ui_source)
}

/// The existing A2UI source for route stem `rel_stem` under `src_root`.
pub fn find_a2ui_source(src_root: &Path, rel_stem: &str) -> Option<PathBuf> {
    if crate::handlers::sanitize_relative_path(rel_stem).is_none() {
        return None;
    }
    let stem = aether_a2ui_compiler::strip_a2ui_extension(rel_stem.trim_start_matches('/'));
    aether_a2ui_compiler::A2UI_EXTENSIONS
        .iter()
        .map(|ext| src_root.join(format!("{stem}{ext}")))
        .find(|p| p.is_file())
}

/// Tier 3 for an A2UI route: compiles the surface messages into a screen.
pub(super) fn compile_a2ui_route(
    clean_route: &str,
    target_file_path: &Path,
    source_code: &str,
    disk_check_io_ms: f64,
    initial_read_us: u64,
) -> Result<ResolvedLayout, LayoutError> {
    let start_compile = std::time::Instant::now();
    let app_cfg = crate::config::get_cached_app_config();
    // `/api/a2ui` once the app lists it in `sandbox.allowed_rpc`.
    let action_url = aether_a2ui_compiler::action_url_for(&app_cfg.sandbox.allowed_rpc);
    let strict = matches!(app_cfg.get_compiler_profile(), aether_common::CompilerProfile::Strict);
    let file_label = target_file_path.display().to_string();
    let opts = aether_a2ui_compiler::CompileOptions {
        file: &file_label,
        route: clean_route,
        action_url,
        strict,
        base_dir: Some(&app_cfg.base_dir),
        ..aether_a2ui_compiler::CompileOptions::default()
    };
    let mut sink = aether_common::DiagnosticSink::new();
    let screen = aether_a2ui_compiler::compile(source_code, &opts, &mut sink);
    for d in &sink.diagnostics {
        aether_log!("🤖 [A2UI] {} {:?} [{}] {}", clean_route, d.severity, d.code, d.message);
    }
    if strict && sink.total_errors > 0 {
        let message = sink
            .diagnostics
            .iter()
            .find(|d| d.severity >= aether_common::DiagnosticSeverity::Error)
            .map(|d| format!("[{}] {}", d.code, d.message))
            .unwrap_or_else(|| format!("A2UI strict compile error in {file_label}"));
        return Err(LayoutError::from(message));
    }
    let Some(screen) = screen else {
        let message = sink
            .diagnostics
            .first()
            .map(|d| format!("[{}] {}", d.code, d.message))
            .unwrap_or_else(|| format!("A2UI compile error in {file_label}"));
        return Err(LayoutError::from(message));
    };
    let mut initial_state = serde_json::Map::new();
    for (k, v) in screen.initial_state() {
        if let Ok(key) = k.to_str() {
            initial_state.insert(key.to_string(), aether_literal_json::literal_value_to_json(&v));
        }
    }
    let state_bytes = serde_json::to_vec(&serde_json::Value::Object(initial_state))
        .unwrap_or_else(|_| b"{}".to_vec());
    let pb_bytes = screen.serialize().map(|b| b.to_vec()).unwrap_or_default();

    let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
    let mut resp = LayoutResponse::new();
    resp.set_lfh(aether_common::lfh(&pb_bytes));
    resp.set_styles_hash(latest_hash_opt.unwrap_or_default());
    resp.set_dynamic_state(&state_bytes);
    resp.set_visual_tree(&pb_bytes);

    let compile_us = start_compile.elapsed().as_micros() as u64;
    let total_io_us = ((disk_check_io_ms * 1000.0) as u64) + initial_read_us;
    Ok((
        resp,
        LayoutSourceType::Tsx,
        3,
        Some(A2UI_EXTENSION_TAG.to_string()),
        compile_us,
        0,
        total_io_us,
        0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a2ui_paths_are_recognized_by_their_double_extension() {
        assert!(is_a2ui_path(Path::new("src/gallery/restaurants.a2ui.json")));
        assert!(is_a2ui_path(Path::new("src/contact.a2ui.jsonl")));
        assert!(!is_a2ui_path(Path::new("src/styles/tokens.json")));
        assert!(!is_a2ui_path(Path::new("src/index.tsx")));
    }

    #[test]
    fn sources_are_found_for_a_route_stem() {
        let dir = std::env::temp_dir().join(format!("a2ui_src_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gallery")).unwrap();
        std::fs::write(dir.join("gallery/contact.a2ui.jsonl"), "").unwrap();
        assert_eq!(
            find_a2ui_source(&dir, "/gallery/contact"),
            Some(dir.join("gallery/contact.a2ui.jsonl"))
        );
        assert_eq!(find_a2ui_source(&dir, "gallery/missing"), None);
        std::fs::remove_dir_all(&dir).ok();
    }
}
