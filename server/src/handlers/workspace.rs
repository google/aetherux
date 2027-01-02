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

use crate::handlers::Query;
use axum::{extract::State, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::state::ServerState;

#[derive(Serialize)]
pub struct WorkspaceMetadata {
    pub default_path: String,
    pub base_path: String,
    pub workspace_root: String,
    pub source_root: String,
    pub project_root: String,
    pub workspace_type: String,
    pub supported_extensions: Vec<String>,
    pub compiler: crate::config::AppCompilerConfig,
    pub scripting: String,
}

pub async fn handle_workspace_metadata(State(state): State<ServerState>) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let pub_path = PathBuf::from(&state.config.routing.dist_dir);
    let workspace_root = if pub_path.is_absolute() {
        pub_path.to_string_lossy().to_string()
    } else {
        state
            .project_root
            .join(pub_path)
            .to_string_lossy()
            .to_string()
    };
    let source_root = get_source_root(&state).to_string_lossy().to_string();
    let project_root = state.project_root.to_string_lossy().to_string();
    let workspace_type = "oss".to_string();

    let default_path = crate::config::get_default_route();
    let base_path = crate::config::get_base_path();
    let app_cfg = crate::config::get_cached_app_config();

    let meta = WorkspaceMetadata {
        default_path,
        base_path,
        workspace_root,
        source_root,
        project_root,
        workspace_type,
        supported_extensions: vec![
            ".kt".to_string(),
            ".kts".to_string(),
            ".swift".to_string(),
            ".tsx".to_string(),
            ".dart".to_string(),
            ".md".to_string(),
            ".html".to_string(),
            ".json".to_string(),
            ".a2ui".to_string(),
            ".a2ui.json".to_string(),
            ".a2ui.jsonl".to_string(),
        ],
        compiler: app_cfg.compiler.clone(),
        scripting: if app_cfg.is_scripting_enabled() {
            "enabled".to_string()
        } else {
            "disabled".to_string()
        },
    };

    Json(meta).into_response()
}

#[derive(Deserialize, Debug, Default)]
pub struct WorkspaceChangesQuery {
    pub since_version: Option<String>,
    pub client_id: Option<String>,
    pub platform: Option<String>,
    pub device: Option<String>,
    pub route: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct WorkspaceChangesResponse {
    pub has_changes: bool,
    pub version: u64,
    pub changes: Vec<crate::state::WorkspaceChangeRecord>,
}

pub async fn handle_workspace_changes(
    Query(query): Query<WorkspaceChangesQuery>,
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let client_id = query
        .client_id
        .clone()
        .or_else(|| {
            headers
                .get("x-aether-client-id")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "studio_default".to_string());

    let platform = query
        .platform
        .clone()
        .or_else(|| {
            headers
                .get("x-aether-platform")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "studio".to_string());

    let device_name = query
        .device
        .clone()
        .or_else(|| {
            headers
                .get("x-aether-device")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "Aether Studio".to_string());

    let route = query.route.clone().unwrap_or_else(|| "/".to_string());
    let remote_addr = crate::handlers::extract_remote_addr(&headers);

    crate::handlers::touch_polling_client(
        &state,
        client_id,
        platform,
        device_name,
        remote_addr,
        route,
        "v2".to_string(),
        "development".to_string(),
    );

    let current_version = state
        .change_version
        .load(std::sync::atomic::Ordering::SeqCst);
    let since_version = query
        .since_version
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    if since_version >= current_version {
        let resp = WorkspaceChangesResponse {
            has_changes: false,
            version: current_version,
            changes: Vec::new(),
        };
        return (
            [(axum::http::header::CACHE_CONTROL, "no-cache, no-store")],
            Json(resp),
        )
            .into_response();
    }

    let changes = if let Ok(guard) = state.recent_changes.read() {
        guard
            .iter()
            .filter(|c| c.version > since_version)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let resp = WorkspaceChangesResponse {
        has_changes: !changes.is_empty(),
        version: current_version,
        changes,
    };

    (
        [(axum::http::header::CACHE_CONTROL, "no-cache, no-store")],
        Json(resp),
    )
        .into_response()
}

#[derive(Serialize)]
pub struct DirItem {
    pub name: String,
    #[serde(rename = "is_dir")]
    pub is_dir: bool,
    pub path: String,
}

#[derive(Deserialize)]
pub struct WorkspaceDiagnosticsQuery {
    pub path: Option<String>,
    pub route: Option<String>,
    pub profile: Option<String>,
    pub force: Option<String>,
}

pub async fn handle_workspace_diagnostics_get(
    Query(query): Query<WorkspaceDiagnosticsQuery>,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let target = query
        .path
        .as_deref()
        .or(query.route.as_deref())
        .unwrap_or_default();
    let is_force = query
        .force
        .as_deref()
        .map_or(false, |f| f == "1" || f == "true" || f == "on");
    let profile_override = query
        .profile
        .as_deref()
        .and_then(aether_web_ssr::CompilerProfile::from_str_opt);
    let requested_profile = profile_override
        .unwrap_or_else(|| crate::config::get_cached_app_config().get_compiler_profile());

    if !crate::jit::is_screen_cache_fresh_for_diagnostics(
        &state,
        target,
        requested_profile,
        is_force,
    ) {
        if let Err(layout_err) = crate::jit::resolve_layout_three_tier(
            &state,
            target,
            None,
            "{}",
            &[],
            None,
            None,
            true,
            Some(requested_profile),
        ) {
            if !layout_err.diagnostics.is_empty() {
                let (clean_stem, canonical_route) =
                    crate::diagnostics::normalize_route_and_stem(target);
                let source_file_rel = format!("src/{}.tsx", clean_stem.trim_start_matches('/'));
                let mut sink = aether_web_ssr::DiagnosticSink::new();
                for d in layout_err.diagnostics {
                    sink.push(d);
                }
                let payload = sink.to_studio_diagnostics(&source_file_rel);
                let summary = crate::diagnostics::RouteDiagnosticsSummary::new(
                    "jit_compile",
                    target,
                    &canonical_route,
                    payload.into(),
                );
                return (
                    axum::http::StatusCode::OK,
                    [
                        ("Content-Type", "application/json; charset=utf-8"),
                        ("Cache-Control", "no-cache, no-store, must-revalidate"),
                    ],
                    Json(summary),
                )
                    .into_response();
            }
        }
    }

    let summary = crate::diagnostics::resolve_route_diagnostics(&state, target);
    (
        axum::http::StatusCode::OK,
        [
            ("Content-Type", "application/json; charset=utf-8"),
            ("Cache-Control", "no-cache, no-store, must-revalidate"),
        ],
        Json(summary),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct WorkspaceFilesQuery {
    pub path: Option<String>,
    pub mode: Option<String>,
}

fn get_source_root(state: &ServerState) -> PathBuf {
    let p = PathBuf::from(&state.config.routing.src_dir);
    if p.is_absolute() {
        p
    } else {
        state.project_root.join(p)
    }
}

fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    if raw.contains('\0') || raw.contains('\\') {
        return None;
    }
    let trimmed = crate::config::strip_base_path(raw).trim_start_matches('/');
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => out.push(part),
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn is_confined_to_root(root: &Path, target: &Path, reject_leaf_symlink: bool) -> bool {
    let Ok(canon_root) = root.canonicalize() else {
        return false;
    };
    if reject_leaf_symlink
        && std::fs::symlink_metadata(target).is_ok_and(|meta| meta.file_type().is_symlink())
    {
        return false;
    }
    if let Ok(canon_target) = target.canonicalize() {
        return canon_target.starts_with(&canon_root);
    }
    let mut ancestor = target.parent();
    while let Some(dir) = ancestor {
        if dir.exists() {
            return dir
                .canonicalize()
                .map_or(false, |c| c.starts_with(&canon_root));
        }
        ancestor = dir.parent();
    }
    false
}

pub async fn handle_workspace_files_get(
    Query(query): Query<WorkspaceFilesQuery>,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let raw_rel_path = query.path.unwrap_or_default();
    let Some(clean_buf) = sanitize_relative_path(&raw_rel_path) else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid workspace path",
        )
            .into_response();
    };
    let rel_path = crate::config::strip_base_path(&raw_rel_path).to_string();
    let layouts_root = get_source_root(&state);
    let abs_path = if clean_buf.as_os_str().is_empty() {
        layouts_root.clone()
    } else {
        layouts_root.join(&clean_buf)
    };

    // 1. Explicit directory browsing mode requested by Studio modal file picker
    if query.mode.as_deref() == Some("browse_dir") {
        if !is_confined_to_root(&layouts_root, &abs_path, false) {
            return (axum::http::StatusCode::NOT_FOUND, "Directory not found").into_response();
        }
        if abs_path.is_dir() {
            return read_dir_entries(&abs_path, &layouts_root).into_response();
        }
    }

    // 2. Canonical route-to-source-file resolution (matches server page resolution: index.tsx ->
    //    index.kt -> index.md -> index.html)
    if let Some(resolved) = crate::handlers::resolve_route_to_source_file(&layouts_root, &rel_path)
    {
        let allowed_md_mount = resolved.abs_path.canonicalize().is_ok_and(|c| {
            c.extension().is_some_and(|e| e == "md" || e == "html")
                && is_confined_to_root(&state.project_root, &c, false)
        });
        if is_confined_to_root(&layouts_root, &resolved.abs_path, false) || allowed_md_mount {
            return serve_workspace_file(
                &resolved.abs_path,
                &rel_path,
                &resolved.rel_path,
                &resolved.canonical_route,
            )
            .await
            .into_response();
        }
    }

    // 3. Exact file match
    if is_confined_to_root(&layouts_root, &abs_path, false) && abs_path.is_file() {
        let resolved_rel = abs_path
            .strip_prefix(&layouts_root)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| rel_path.clone());
        let canonical_route =
            crate::handlers::resolve_source_file_to_canonical_route(&resolved_rel);
        return serve_workspace_file(&abs_path, &rel_path, &resolved_rel, &canonical_route)
            .await
            .into_response();
    }

    // 4. Fallback for directory listing if path is an explicit folder without an index file
    if is_confined_to_root(&layouts_root, &abs_path, false) && abs_path.is_dir() {
        return read_dir_entries(&abs_path, &layouts_root).into_response();
    }

    (
        axum::http::StatusCode::NOT_FOUND,
        format!("Path not found: {}", rel_path),
    )
        .into_response()
}

fn read_dir_entries(abs_path: &Path, layouts_root: &Path) -> axum::response::Response {
    let canon_root = layouts_root.canonicalize().ok();
    match std::fs::read_dir(abs_path) {
        Ok(entries) => {
            let mut items = Vec::new();
            for entry_res in entries {
                if let Ok(entry) = entry_res {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let entry_path = entry.path();
                    if let Some(ref root) = canon_root {
                        if !entry_path.canonicalize().is_ok_and(|c| c.starts_with(root)) {
                            continue;
                        }
                    }
                    let is_dir = entry_path.is_dir();
                    let rel_entry_path = match entry_path.strip_prefix(layouts_root) {
                        Ok(p) => p.to_string_lossy().to_string(),
                        Err(_) => name.clone(),
                    };

                    items.push(DirItem {
                        name,
                        is_dir,
                        path: rel_entry_path,
                    });
                }
            }
            items.sort_by(|a, b| {
                if a.is_dir != b.is_dir {
                    b.is_dir.cmp(&a.is_dir)
                } else {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                }
            });
            Json(items).into_response()
        }
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error reading directory: {:?}", e),
        )
            .into_response(),
    }
}

async fn serve_workspace_file(
    file_path: &Path,
    original_rel_path: &str,
    resolved_rel_path: &str,
    canonical_route: &str,
) -> impl IntoResponse {
    let mtime = std::fs::metadata(file_path)
        .and_then(|m| m.modified())
        .map(|t| {
            t.duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        })
        .unwrap_or(0);

    let clean_route = if canonical_route.starts_with('/') {
        canonical_route.to_string()
    } else {
        format!("/{}", canonical_route)
    };

    match std::fs::read_to_string(file_path) {
        Ok(content) => (
            axum::http::StatusCode::OK,
            [
                ("Content-Type", "text/plain; charset=utf-8"),
                ("Cache-Control", "no-cache, no-store, must-revalidate"),
                ("X-Aether-File-Mtime", &mtime.to_string()),
                ("X-Aether-Resolved-Path", resolved_rel_path),
                ("X-Aether-Canonical-Route", &clean_route),
                ("X-Aether-Diagnostics-Route", &clean_route),
            ],
            content,
        )
            .into_response(),
        Err(e) => (
            axum::http::StatusCode::NOT_FOUND,
            format!("File not found: {} (Error: {})", original_rel_path, e),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct SaveFileRequest {
    pub path: String,
    pub content: String,
}

pub async fn handle_save_workspace_file(
    State(state): State<ServerState>,
    Json(payload): Json<SaveFileRequest>,
) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let Some(clean_buf) = sanitize_relative_path(&payload.path) else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid workspace path",
        )
            .into_response();
    };
    if clean_buf.as_os_str().is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid workspace path",
        )
            .into_response();
    }
    let layouts_root = get_source_root(&state);
    let abs_path = layouts_root.join(&clean_buf);
    if !is_confined_to_root(&layouts_root, &abs_path, true) {
        return (
            axum::http::StatusCode::FORBIDDEN,
            "Path outside workspace root",
        )
            .into_response();
    }

    match std::fs::write(&abs_path, &payload.content) {
        Ok(_) => (axum::http::StatusCode::OK, "File saved successfully").into_response(),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to save file: {:?}", e),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tower::ServiceExt;

    fn make_state(project_root: PathBuf) -> ServerState {
        let mut cfg = crate::config::ServerConfig::default();
        cfg.routing.src_dir = "src".to_string();
        cfg.routing.dist_dir = "dist".to_string();
        ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: cfg,
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Development,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "development".to_string(),
            project_root: project_root.clone(),
            aether_root: project_root,
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        }
    }

    #[tokio::test]
    async fn workspace_files_reject_path_traversal_and_symlinks() {
        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let tmp = std::env::temp_dir().join(format!(
            "aether_workspace_traversal_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src_dir = tmp.join("app/src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let outside_secret = tmp.join("secret.txt");
        let outside_dangling = tmp.join("dangling_target.txt");
        std::fs::write(&outside_secret, "TOP_SECRET").unwrap();
        std::fs::write(src_dir.join("hello.tsx"), "export default () => null;").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_secret, src_dir.join("escape_link.tsx")).unwrap();
            std::os::unix::fs::symlink(&outside_dangling, src_dir.join("dangling_link.tsx"))
                .unwrap();
        }

        let app = crate::handlers::build_router(make_state(tmp.join("app")));

        // 1. Traversal read & browse_dir fail with 400.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/dev/workspace/files?path=../../secret.txt")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/dev/workspace/files?mode=browse_dir&path=..")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        // 2. Traversal write fails and leaves outside target nonexistent.
        let outside_write = tmp.join("pwned.txt");
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/dev/workspace/files")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"path":"../../pwned.txt","content":"PWNED"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        assert!(!outside_write.exists());

        // 3. Symlink escape on read and dangling/existing symlink on write are rejected.
        #[cfg(unix)]
        {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/_aether/api/dev/workspace/files?path=escape_link.tsx")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::NOT_FOUND);

            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/_aether/api/dev/workspace/files")
                        .header("content-type", "application/json")
                        .body(Body::from(
                            r#"{"path":"dangling_link.tsx","content":"PWNED_SYMLINK"}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::FORBIDDEN);
            assert!(!outside_dangling.exists());
        }

        // 4. Legitimate in-root read and write still succeed.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/dev/workspace/files?path=hello.tsx")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/dev/workspace/files")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"path":"saved.tsx","content":"export default () => 1;"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            std::fs::read_to_string(src_dir.join("saved.tsx")).unwrap(),
            "export default () => 1;"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
