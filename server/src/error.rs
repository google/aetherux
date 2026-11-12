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

//! error.rs
//! RFC 7807 Problem Details structured error handling for Aether SDUI Server.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    pub code: String,
}

impl ProblemDetails {
    pub fn new(
        status: StatusCode,
        code: &'static str,
        title: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            problem_type: format!("https://aetherux.dev/errors/{}", code),
            title: title.to_string(),
            status: status.as_u16(),
            detail: detail.into(),
            instance: None,
            code: code.to_string(),
        }
    }

    pub fn with_instance(mut self, instance: impl Into<String>) -> Self {
        self.instance = Some(instance.into());
        self
    }
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = serde_json::to_string(&self).unwrap_or_else(|_| "{}".to_string());
        (status, [("Content-Type", "application/problem+json; charset=utf-8")], body)
            .into_response()
    }
}

pub mod error_codes {
    pub const ERR_SDUI_BUDGET_EXCEEDED: &str = "ERR_SDUI_BUDGET_EXCEEDED";
    pub const ERR_SDUI_ARENA_EXHAUSTED: &str = "ERR_SDUI_ARENA_EXHAUSTED";
    pub const ERR_SDUI_PAYLOAD_TOO_LARGE: &str = "ERR_SDUI_PAYLOAD_TOO_LARGE";
    pub const ERR_SDUI_MAX_SUBSCRIBERS_EXCEEDED: &str = "ERR_SDUI_MAX_SUBSCRIBERS_EXCEEDED";
    pub const ERR_SDUI_INVALID_LAYOUT: &str = "ERR_SDUI_INVALID_LAYOUT";
    pub const ERR_SDUI_NOT_FOUND: &str = "ERR_SDUI_NOT_FOUND";
    pub const ERR_SDUI_INTERNAL_ERROR: &str = "ERR_SDUI_INTERNAL_ERROR";
    pub const ERR_SDUI_UNAUTHENTICATED: &str = "ERR_SDUI_UNAUTHENTICATED";
    pub const ERR_SDUI_FORBIDDEN: &str = "ERR_SDUI_FORBIDDEN";
    pub const ERR_SDUI_AUTH_UNAVAILABLE: &str = "ERR_SDUI_AUTH_UNAVAILABLE";
}
