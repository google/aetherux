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

// REST and SSE Handlers for Client Runtime Telemetry & Logs

use aether_web_ssr::ProtoParse as _;
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use layout_rust_proto::ClientLogBatch;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

use crate::aether_log;
use crate::handlers::negotiate::{request_encoding, BodyEncoding};
use crate::handlers::Query;
use crate::runtime_logs::{IngestLogPayload, LogEntry, LogLevel};
use crate::state::ServerState;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GetLogsQuery {
    pub level: Option<String>,
    pub tag: Option<String>,
    pub source: Option<String>,
    pub grep: Option<String>,
    pub epoch: Option<serde_json::Value>,
    pub limit: Option<serde_json::Value>,
    pub format: Option<String>,
}

impl GetLogsQuery {
    pub fn epoch_num(&self) -> Option<u64> {
        match &self.epoch {
            Some(serde_json::Value::Number(n)) => n.as_u64(),
            Some(serde_json::Value::String(s)) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn limit_num(&self) -> Option<usize> {
        match &self.limit {
            Some(serde_json::Value::Number(n)) => n.as_u64().map(|v| v as usize),
            Some(serde_json::Value::String(s)) => s.parse().ok(),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub struct GetLogsResponse {
    pub status: &'static str,
    pub current_epoch: u64,
    pub total_buffered: usize,
    pub count: usize,
    pub logs: Vec<LogEntry>,
}

/// Ingests client runtime logs (POST /_aether/api/dev/logs or POST /log-browser-error).
///
/// Web clients post JSON (`IngestLogPayload`). Native SDKs post a protobuf
/// `ClientLogBatch` with `Content-Type: application/x-protobuf`, and get an
/// empty `204 No Content` back. Both feed the same buffer.
pub async fn handle_post_client_log(
    State(state): State<ServerState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/logs").await
    {
        return resp;
    }
    let encoding = request_encoding(&headers);
    let payload = match encoding {
        BodyEncoding::Json => match serde_json::from_slice::<IngestLogPayload>(&body) {
            Ok(p) => p,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "status": "error",
                        "error": format!("Invalid JSON payload: {}", e)
                    })),
                )
                    .into_response();
            }
        },
        BodyEncoding::Proto => match ClientLogBatch::parse(&body) {
            Ok(batch) => ingest_payload_from_proto(&batch),
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    format!("Invalid ClientLogBatch payload: {:?}", e),
                )
                    .into_response();
            }
        },
    };

    let current_epoch = state.change_version.load(Ordering::Relaxed);
    let ingested = state.log_buffer.ingest(payload, current_epoch);

    for entry in &ingested {
        if entry.level >= LogLevel::WARN {
            aether_log!(
                "📱 [{}] [{}] [{}] {}",
                entry.level.as_str(),
                entry.source,
                entry.tag,
                entry.message
            );
        }
    }

    if encoding == BodyEncoding::Proto {
        return StatusCode::NO_CONTENT.into_response();
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "ok",
            "ingested_count": ingested.len(),
            "epoch": current_epoch,
        })),
    )
        .into_response()
}

/// Converts a protobuf `ClientLogBatch` into the batch form of the JSON payload,
/// so both encodings share one normalization path.
fn ingest_payload_from_proto(batch: &ClientLogBatch) -> IngestLogPayload {
    fn non_empty(s: String) -> Option<String> {
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    let logs = batch
        .entries()
        .iter()
        .map(|e| IngestLogPayload {
            level: non_empty(e.level().to_string()),
            tag: non_empty(e.tag().to_string()),
            source: non_empty(e.source().to_string()),
            message: non_empty(e.message().to_string()),
            stack: e.has_stack().then(|| e.stack().to_string()),
            file: e.has_file().then(|| e.file().to_string()),
            lineno: e.has_line().then(|| e.line()),
            colno: e.has_column().then(|| e.column()),
            ..Default::default()
        })
        .collect();
    IngestLogPayload { logs: Some(logs), ..Default::default() }
}

/// Queries buffered runtime logs (GET /_aether/api/dev/logs).
pub async fn handle_get_client_logs(
    headers: HeaderMap,
    State(state): State<ServerState>,
    Query(query): Query<GetLogsQuery>,
) -> Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/logs").await
    {
        return resp;
    }
    let min_lvl = query.level.as_deref().map(LogLevel::from_str);
    let current_epoch = state.change_version.load(Ordering::Relaxed);
    let limit = query.limit_num().unwrap_or(50).max(1).min(2000);

    let logs = state.log_buffer.query(
        min_lvl,
        query.tag.as_deref(),
        query.source.as_deref(),
        query.grep.as_deref(),
        query.epoch_num(),
        limit,
    );

    let format_mode = query.format.as_deref().unwrap_or("json").to_lowercase();

    match format_mode.as_str() {
        "ai" => {
            let active_route = crate::config::get_default_route();
            let ai_prompt = build_ai_prompt(&logs, current_epoch, &active_route);
            (StatusCode::OK, [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")], ai_prompt)
                .into_response()
        }
        "terminal" => {
            let mut out = String::new();
            for entry in &logs {
                out.push_str(&format_terminal_log(entry));
                out.push('\n');
            }
            if out.is_empty() {
                out =
                    "✨ [Aether Logs] No runtime log entries matching active filter.\n".to_string();
            }
            (StatusCode::OK, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], out)
                .into_response()
        }
        _ => {
            let total = state.log_buffer.len();
            (
                StatusCode::OK,
                Json(GetLogsResponse {
                    status: "ok",
                    current_epoch,
                    total_buffered: total,
                    count: logs.len(),
                    logs,
                }),
            )
                .into_response()
        }
    }
}

/// Clears in-memory log buffer (POST /_aether/api/dev/logs/clear).
pub async fn handle_clear_client_logs(State(state): State<ServerState>) -> impl IntoResponse {
    if state.mode != "development" {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    state.log_buffer.clear();
    aether_log!("🧹 [Logs] Cleared in-memory runtime log buffer");
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "cleared",
            "message": "Runtime log buffer successfully cleared."
        })),
    )
        .into_response()
}

/// Real-time streaming log feed (GET /_aether/api/dev/logs/stream).
pub async fn handle_stream_client_logs(
    headers: HeaderMap,
    State(state): State<ServerState>,
) -> Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/logs/stream").await
    {
        return resp;
    }
    let rx = state.log_buffer.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(entry) => {
            let json_str = serde_json::to_string(&entry).unwrap_or_default();
            let event = Event::default().event("log").data(json_str);
            Some(Ok::<Event, Infallible>(event))
        }
        Err(_) => None,
    });

    let sse = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"));

    (
        [
            (header::CACHE_CONTROL, "no-cache, no-transform"),
            (axum::http::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        sse,
    )
        .into_response()
}

/// Formats a single LogEntry for ANSI terminal display.
pub fn format_terminal_log(e: &LogEntry) -> String {
    let dt = format_timestamp_compact(e.timestamp);
    let (badge, color_code) = match e.level {
        LogLevel::FATAL => ("🚨 FATAL", "\x1b[1;31m"),
        LogLevel::ERROR => ("❌ ERROR", "\x1b[31m"),
        LogLevel::WARN => ("⚠️  WARN ", "\x1b[33m"),
        LogLevel::INFO => ("ℹ️  INFO ", "\x1b[36m"),
        LogLevel::DEBUG => ("🔍 DEBUG", "\x1b[90m"),
    };
    let reset = "\x1b[0m";
    let dim = "\x1b[90m";
    let bold = "\x1b[1m";

    let occ_str = if e.occurrences > 1 {
        format!(" {}[x{}]{}", dim, e.occurrences, reset)
    } else {
        String::new()
    };

    let loc_str = if let Some(ref loc) = e.location {
        let file = loc.file.as_deref().unwrap_or("unknown");
        let line = loc.line.unwrap_or(1);
        let col = loc.column.unwrap_or(1);
        format!("\n              {}--> {}:{}:{}{}", dim, file, line, col, reset)
    } else {
        String::new()
    };

    let stack_str = if let Some(ref stack) = e.stack {
        let lines: Vec<&str> = stack.lines().take(4).collect();
        if !lines.is_empty() {
            format!(
                "\n              {}Stack: {}{}",
                dim,
                lines.join("\n                     "),
                reset
            )
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    format!(
        "{}{}  {}{}  [{}]{} {}{}{}{}",
        dim, dt, color_code, badge, e.tag, reset, bold, e.message, reset, occ_str
    ) + &loc_str
        + &stack_str
}

fn format_timestamp_compact(epoch_ms: u64) -> String {
    let secs = epoch_ms / 1000;
    let millis = epoch_ms % 1000;
    let s = secs % 60;
    let m = (secs / 60) % 60;
    let h = (secs / 3600) % 24;
    format!("{:02}:{:02}:{:02}.{:03}", h, m, s, millis)
}

/// Generates a root-cause prioritized AI prompt from matching runtime log entries.
pub fn build_ai_prompt(logs: &[LogEntry], current_epoch: u64, active_route: &str) -> String {
    let relevant: Vec<&LogEntry> = logs.iter().filter(|e| e.level >= LogLevel::WARN).collect();

    // Prefer current epoch if any match, otherwise take recent
    let epoch_matches: Vec<&LogEntry> =
        relevant.iter().filter(|e| e.reload_epoch == current_epoch).cloned().collect();

    let display_logs = if !epoch_matches.is_empty() { epoch_matches } else { relevant };

    if display_logs.is_empty() {
        return "✨ No active runtime errors or warnings detected in the application log stream."
            .to_string();
    }

    // Heuristic 1: The earliest fatal/error is the Root Cause Candidate
    let root_cause = display_logs.iter().find(|e| e.level >= LogLevel::ERROR);

    let mut body = format!(
        "Please resolve the following **{} client runtime issue(s)** detected in the running application:\n\n",
        display_logs.len()
    );

    body.push_str("### Runtime Context\n");
    body.push_str(&format!("- **Active Screen Route**: `{}`\n", active_route));
    body.push_str(&format!("- **Code Epoch**: `{}`\n", current_epoch));
    body.push_str(&format!("- **Total Flagged Issues**: {}\n\n", display_logs.len()));

    if let Some(rc) = root_cause {
        body.push_str("### Root Cause Candidate (First Error in Burst)\n");
        let loc = if let Some(ref l) = rc.location {
            format!(
                " at `{}:{}:{}`",
                l.file.as_deref().unwrap_or(""),
                l.line.unwrap_or(1),
                l.column.unwrap_or(1)
            )
        } else {
            String::new()
        };
        body.push_str(&format!("1. **[{}] {}**{}\n", rc.level.as_str(), rc.tag, loc));
        body.push_str(&format!("   - **Message**: `{}`\n", rc.message));
        if rc.occurrences > 1 {
            body.push_str(&format!(
                "   - **Occurrences**: fired {} times in succession\n",
                rc.occurrences
            ));
        }
        if let Some(ref st) = rc.stack {
            let st_clean = st.trim();
            if !st_clean.is_empty() {
                body.push_str("   - **Stack Trace**:\n     ```\n");
                for line in st_clean.lines().take(5) {
                    body.push_str(&format!("     {}\n", line));
                }
                body.push_str("     ```\n");
            }
        }
        body.push('\n');
    }

    // List remaining findings
    let remaining: Vec<&&LogEntry> = display_logs
        .iter()
        .filter(|e| root_cause.map(|rc| rc.id != e.id).unwrap_or(true))
        .collect();

    if !remaining.is_empty() {
        body.push_str("### Secondary Findings\n");
        for (idx, e) in remaining.iter().take(5).enumerate() {
            let loc = if let Some(ref l) = e.location {
                format!(" at `{}:{}`", l.file.as_deref().unwrap_or(""), l.line.unwrap_or(1))
            } else {
                String::new()
            };
            body.push_str(&format!(
                "{}. **[{}] {}**{} — `{}`\n",
                idx + 2,
                e.level.as_str(),
                e.tag,
                loc,
                e.message
            ));
        }
        if remaining.len() > 5 {
            body.push_str(&format!(
                "   *(+ {} additional findings omitted for brevity)*\n",
                remaining.len() - 5
            ));
        }
        body.push('\n');
    }

    body.push_str("### Instructions\n");
    body.push_str(
        "1. Inspect the source file and line flagged in the Root Cause Candidate above.\n",
    );
    body.push_str("2. Fix the error by adding defensive guards, correcting state bindings, or fixing missing resources.\n");
    body.push_str("3. Verify the fix in the terminal with `bin/aether logs --errors` to ensure zero runtime exceptions.\n");

    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_logs::LogBuffer;
    use aether_web_ssr::ProtoSerialize as _;
    use layout_rust_proto::ClientLogEntry;

    fn serialized_batch() -> Vec<u8> {
        let mut located = ClientLogEntry::new();
        located.set_level("WARN");
        located.set_tag("Compose");
        located.set_source("android:client");
        located.set_message("slow frame");
        located.set_stack("at Foo.bar()");
        located.set_file("Screen.kt");
        located.set_line(12);
        located.set_column(4);

        let mut bare = ClientLogEntry::new();
        bare.set_message("no metadata");

        let mut batch = ClientLogBatch::new();
        batch.entries_mut().push(located);
        batch.entries_mut().push(bare);
        batch.serialize().expect("serialize ClientLogBatch")
    }

    #[test]
    fn proto_batch_maps_every_entry() {
        let batch = ClientLogBatch::parse(&serialized_batch()).expect("parse ClientLogBatch");
        let payload = ingest_payload_from_proto(&batch);
        let logs = payload.logs.expect("proto payloads are always batches");
        assert_eq!(logs.len(), 2);

        let located = &logs[0];
        assert_eq!(located.level.as_deref(), Some("WARN"));
        assert_eq!(located.tag.as_deref(), Some("Compose"));
        assert_eq!(located.source.as_deref(), Some("android:client"));
        assert_eq!(located.message.as_deref(), Some("slow frame"));
        assert_eq!(located.stack.as_deref(), Some("at Foo.bar()"));
        assert_eq!(located.file.as_deref(), Some("Screen.kt"));
        assert_eq!(located.lineno, Some(12));
        assert_eq!(located.colno, Some(4));

        // Unset proto fields become `None`, so the buffer applies its defaults.
        let bare = &logs[1];
        assert_eq!(bare.message.as_deref(), Some("no metadata"));
        assert_eq!(bare.level, None);
        assert_eq!(bare.stack, None);
        assert_eq!(bare.file, None);
        assert_eq!(bare.lineno, None);
    }

    #[test]
    fn proto_batch_ingests_with_source_location() {
        let batch = ClientLogBatch::parse(&serialized_batch()).expect("parse ClientLogBatch");
        let buffer = LogBuffer::new(16, None);
        let ingested = buffer.ingest(ingest_payload_from_proto(&batch), 7);

        assert_eq!(ingested.len(), 2);
        assert_eq!(ingested[0].level, LogLevel::WARN);
        assert_eq!(ingested[0].reload_epoch, 7);
        let location = ingested[0].location.as_ref().expect("location from file/line");
        assert_eq!(location.file.as_deref(), Some("Screen.kt"));
        assert_eq!(location.line, Some(12));
        assert_eq!(location.column, Some(4));
        assert!(ingested[1].location.is_none());
    }
}
