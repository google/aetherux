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

//! `GET /_aether/api/v1/mcp_apps/resolve` and `GET /_aether/api/v1/mcp_apps/resource`: MCP App
//! embed resolution and the HTML proxy (see [`crate::mcp_apps`]).
//!
//! The handlers read only the query: the app user's cookies and other request
//! headers never reach the upstream MCP server.

use axum::extract::Query;
use axum::response::Response;

use crate::mcp_apps;

/// `GET /_aether/api/v1/mcp_apps/resolve?uri=<ui://…>[&server=<name>][&accept=html]`.
pub async fn handle_mcp_app_resolve(Query(pairs): Query<Vec<(String, String)>>) -> Response {
    let service = mcp_apps::service();
    let app = crate::config::get_cached_app_config();
    let cfg = service.config_for(&app);
    mcp_apps::handle_resolve_with_app(service, &cfg, Some(app.as_ref()), &pairs).await
}

/// `GET /_aether/api/v1/mcp_apps/resource?server=<s>&uri=<…>&v=<hash>[&format=html|aether]`.
pub async fn handle_mcp_app_content(Query(pairs): Query<Vec<(String, String)>>) -> Response {
    let service = mcp_apps::service();
    let app = crate::config::get_cached_app_config();
    let cfg = service.config_for(&app);
    mcp_apps::handle_content_with_app(service, &cfg, Some(app.as_ref()), &pairs).await
}
