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

//! health.rs
//! Orchestrator and load-balancer liveness and readiness probe handlers.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use serde_json::json;
use std::sync::atomic::Ordering;

use crate::state::ServerState;

/// Liveness probe: returns 200 OK as long as the HTTP event loop is responsive.
pub async fn handle_healthz() -> impl IntoResponse {
    (
        StatusCode::OK,
        [("Content-Type", "application/json; charset=utf-8")],
        Json(json!({
            "status": "ok",
            "timestamp": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        })),
    )
}

/// Readiness probe: returns 200 OK when the server is ready to accept traffic,
/// and 503 Service Unavailable when starting up or draining during graceful shutdown.
pub async fn handle_readyz(State(state): State<ServerState>) -> impl IntoResponse {
    if state.is_ready.load(Ordering::SeqCst) {
        (
            StatusCode::OK,
            [("Content-Type", "application/json; charset=utf-8")],
            Json(json!({
                "status": "ready",
                "mode": state.mode,
            })),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [("Content-Type", "application/json; charset=utf-8")],
            Json(json!({
                "status": "not_ready",
                "detail": "Server is initializing or draining traffic during shutdown",
            })),
        )
    }
}
