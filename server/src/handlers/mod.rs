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

pub mod dev_logs;
pub mod health;
pub mod launch;
pub mod layout;
pub mod mcp_app;
pub mod native_assets;
pub mod negotiate;
pub mod push;
pub mod resources;
#[cfg(test)]
mod state_delivery_tests;
pub mod studio;
pub mod subscribe;
pub mod workspace;

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    response::IntoResponse,
    routing::{get, post},
    Router,
};

use aether_web_ssr::ProtoSerialize;
#[cfg(feature = "bazel")]
use aether_wire::Canonical;
use layout_rust_proto::{LayoutResponse, NodeType, UINode, UIScreen};

use crate::aether_log;
use crate::state::ServerState;

pub fn build_router(state: ServerState) -> Router {
    let sse_router =
        Router::new().route("/_aether/api/v1/subscribe", get(subscribe::handle_subscribe));

    let max_body_render = state.config.server.max_body_size_render_bytes;
    let max_body_publish = state.config.server.max_body_size_publish_bytes;

    let standard_router = Router::new()
        .route("/healthz", get(health::handle_healthz))
        .route("/readyz", get(health::handle_readyz))
        .route("/_aether/healthz", get(health::handle_healthz))
        .route("/_aether/readyz", get(health::handle_readyz))
        .route("/", get(handle_root_request))
        .route("/sitemap.xml", get(handle_sitemap_request))
        .route("/robots.txt", get(handle_robots_request))
        .route("/_aether/docs/manifest.json", get(handle_docs_manifest_request))
        .route("/_aether/docs/search_index.json", get(handle_docs_search_index_request))
        .route("/_aether/docs/llms.txt", get(handle_docs_llms_txt_request))
        .route("/docs/manifest.json", get(handle_docs_manifest_request))
        .route("/docs/search_index.json", get(handle_docs_search_index_request))
        .route("/docs/llms.txt", get(handle_docs_llms_txt_request))
        .route("/llms.txt", get(handle_docs_llms_txt_request))
        .route("/_aether/styles/{*css_hash}", get(handle_static_css_request))
        .route("/_aether/icons/{*icon_file}", get(handle_static_icon_bundle_request))
        .route("/_aether/studio", get(studio::serve_studio_root))
        .route("/_aether/studio/{*asset_path}", get(studio::serve_studio_asset))
        .route("/_aether/sw.js", get(push::handle_service_worker))
        .route("/_aether/api/v1/client_versions", get(handle_client_versions_request))
        .route("/_aether/api/v1/push/register", post(push::handle_push_register))
        .route("/_aether/api/v1/push/unregister", post(push::handle_push_unregister))
        .route("/_aether/api/v1/resources/{resource_id}", get(resources::handle_resource_request))
        .route(crate::mcp_apps::RESOLVE_PATH, get(mcp_app::handle_mcp_app_resolve))
        .route(crate::mcp_apps::CONTENT_PATH, get(mcp_app::handle_mcp_app_content))
        .route(
            "/_aether/api/v1/publish",
            post(subscribe::handle_publish).layer(DefaultBodyLimit::max(max_body_publish)),
        )
        .route(
            "/_aether/api/v1/subscribe/token",
            post(subscribe::handle_subscribe_token).layer(DefaultBodyLimit::max(max_body_publish)),
        )
        .route("/_aether/api/dev/workspace/metadata", get(workspace::handle_workspace_metadata))
        .route("/_aether/api/dev/workspace/changes", get(workspace::handle_workspace_changes))
        .route(
            "/_aether/api/dev/workspace/files",
            get(workspace::handle_workspace_files_get)
                .post(workspace::handle_save_workspace_file)
                .layer(DefaultBodyLimit::max(max_body_publish)),
        )
        .route(
            "/_aether/api/dev/workspace/diagnostics",
            get(workspace::handle_workspace_diagnostics_get),
        )
        .route("/_aether/api/dev/node_metrics", get(layout::handle_dev_node_metrics_request))
        .route(
            aether_web_ssr::csp::DEV_REPORT_PATH,
            post(crate::security::handle_dev_csp_report)
                .layer(DefaultBodyLimit::max(crate::security::CSP_REPORT_MAX_BYTES)),
        )
        .route("/_aether/dev/api/cache/clear", post(handle_clear_cache))
        .route("/_aether/api/dev/cache/clear", post(handle_clear_cache))
        .route("/_aether/api/v1/reload", post(handle_reload_broadcast))
        .route("/_aether/api/dev/reload", post(handle_reload_broadcast))
        .route("/_aether/api/dev/clients", get(handle_connected_clients_request))
        .route("/_aether/api/dev/status", get(handle_connected_clients_request))
        .route("/_aether/api/dev/heartbeat", get(handle_dev_heartbeat).post(handle_dev_heartbeat))
        .route(
            "/_aether/api/dev/disconnect",
            get(handle_dev_disconnect).post(handle_dev_disconnect),
        )
        .route(
            "/_aether/api/dev/logs",
            get(dev_logs::handle_get_client_logs).post(dev_logs::handle_post_client_log),
        )
        .route("/_aether/api/dev/logs/clear", post(dev_logs::handle_clear_client_logs))
        .route("/_aether/api/dev/logs/stream", get(dev_logs::handle_stream_client_logs))
        .route("/log-browser-error", post(dev_logs::handle_post_client_log))
        .fallback(handle_fallback_with_proxy)
        .layer(DefaultBodyLimit::max(max_body_render))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::security::csp_middleware))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::security::security_headers_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::compression::compression_middleware,
        ));

    Router::new().merge(sse_router).merge(standard_router).with_state(state)
}

pub fn get_dist_dir(state: &ServerState) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(&state.config.routing.dist_dir);
    if p.is_absolute() {
        p
    } else {
        state.project_root.join(p)
    }
}

/// Validates a URL/path segment as a safe relative path (rejects NUL, backslashes, `..`,
/// root markers, and platform prefixes) and returns its normalized relative `PathBuf`.
pub fn sanitize_relative_path(raw: &str) -> Option<std::path::PathBuf> {
    if raw.contains('\0') || raw.contains('\\') {
        return None;
    }
    let trimmed = raw.trim_start_matches('/');
    let mut out = std::path::PathBuf::new();
    for comp in std::path::Path::new(trimmed).components() {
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

/// Resolves `root.join(rel)` only if `rel` is non-empty and its canonical path stays within
/// `root.canonicalize()` and points to a regular file. Returns `root.join(rel)` so callers
/// (e.g. `static_cache::get_cached_static_file`) receive the same uncanonicalized key shape
/// indexed by `init_static_manifest` when `app_root` or `dist_dir` traverses symlinks or `.`.
pub fn resolve_confined_file(
    root: &std::path::Path,
    rel: &std::path::Path,
) -> Option<std::path::PathBuf> {
    if rel.as_os_str().is_empty() {
        return None;
    }
    let canon_root = root.canonicalize().ok()?;
    let target = root.join(rel);
    let canon_target = target.canonicalize().ok()?;
    if canon_target.starts_with(&canon_root) && canon_target.is_file() {
        Some(target)
    } else {
        None
    }
}

/// Verifies that writing/copying to `root.join(rel)` cannot escape `root` via existing
/// symlinks (including dangling leaf symlinks) or symlinked ancestor directories.
pub fn is_confined_dest_for_write(root: &std::path::Path, rel: &std::path::Path) -> bool {
    if rel.as_os_str().is_empty() {
        return false;
    }
    let Ok(canon_root) = root.canonicalize() else {
        return false;
    };
    let target = root.join(rel);
    if std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return false;
    }
    if let Ok(canon_target) = target.canonicalize() {
        return canon_target.starts_with(&canon_root);
    }
    let mut ancestor = target.parent();
    while let Some(dir) = ancestor {
        if dir.exists() {
            return dir.canonicalize().map_or(false, |c| c.starts_with(&canon_root));
        }
        ancestor = dir.parent();
    }
    false
}

/// Enforces that dev client/log inspection endpoints are only reachable in development mode
/// or when `server.enable_dev_endpoints` is explicitly opted in (and passes `server.auth` when enabled).
pub(super) async fn require_dev_endpoint_access(
    state: &ServerState,
    headers: &axum::http::HeaderMap,
    route_path: &str,
) -> Result<(), axum::response::Response> {
    if state.mode == "development" {
        return Ok(());
    }
    let app_cfg = crate::config::get_cached_app_config();
    let enabled = state.config.server.enable_dev_endpoints || app_cfg.server.enable_dev_endpoints;
    if !enabled {
        return Err((axum::http::StatusCode::NOT_FOUND, "Not Found").into_response());
    }
    if let Some(authenticator) = crate::auth::resolve_authenticator(state, &app_cfg) {
        match authenticator.authenticate(headers).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(crate::auth::auth_error_response(
                route_path,
                &crate::auth::AuthError::unauthenticated(
                    "authentication required for dev endpoint",
                ),
            )),
            Err(err) => Err(crate::auth::auth_error_response(route_path, &err)),
        }
    } else if app_cfg.auth_policy().mode.is_enabled() {
        Err(crate::auth::auth_error_response(
            route_path,
            &crate::auth::AuthError::unauthenticated("authentication required for dev endpoint"),
        ))
    } else {
        Ok(())
    }
}

mod dev_clients;
mod docs;
mod fallback;
mod route_source;
mod static_assets;
#[cfg(test)]
#[path = "handlers_tests.rs"]
mod tests;

pub use aether_md_compiler::{
    build_markdown_screen_pure_pb, extract_markdown_metadata, extract_markdown_title, slugify,
    DocMetadata, HeadingInfo,
};
pub use dev_clients::*;
pub(crate) use docs::*;
pub use fallback::*;
pub use route_source::*;
use static_assets::*;
