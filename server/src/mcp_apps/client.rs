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

//! A minimal MCP client over Streamable HTTP (JSON-RPC 2.0), just enough to
//! read one resource: `initialize`, the `notifications/initialized`
//! notification, then `resources/read`.
//!
//! Every request is built from scratch from the server's config: the app
//! user's request (cookies, authorization, anything else) never reaches the
//! upstream server. Redirects are not followed, so a configured credential
//! never leaves the configured origin. Blocking; callers run it on a blocking
//! thread under a deadline.

use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// The protocol version the client asks for in `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
/// `clientInfo.name` in `initialize`.
pub const CLIENT_NAME: &str = "aetherux-server";
const CLIENT_VERSION: &str = "1.0.0";
/// Largest upstream response body read (JSON or the SSE stream up to the
/// response).
pub const MAX_UPSTREAM_BYTES: u64 = 16 * 1024 * 1024;
/// JSON-RPC error code for an unknown resource (MCP `resources/read`).
const RESOURCE_NOT_FOUND: i64 = -32002;

/// Why a resource could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpClientError {
    /// The deadline passed.
    Timeout(String),
    /// The server says the resource does not exist.
    NotFound(String),
    /// Anything else the upstream server or the network got wrong.
    Upstream(String),
}

/// Where and how to reach one MCP server.
#[derive(Clone, Debug)]
pub struct McpTarget {
    pub url: String,
    /// Config headers (already validated).
    pub headers: Vec<(String, String)>,
    /// `Authorization: Bearer <token>`, from the server's credential provider.
    pub bearer_token: Option<String>,
}

/// Reads `uri` from the server at `target` and returns the `resources/read`
/// JSON-RPC `result`.
pub fn read_resource(
    target: &McpTarget,
    uri: &str,
    deadline: Instant,
) -> Result<Value, McpClientError> {
    if let Some(token) = &target.bearer_token {
        if !is_visible_ascii(token) {
            return Err(McpClientError::Upstream(
                "the MCP credential holds characters a header cannot carry".to_string(),
            ));
        }
    }
    let agent = ureq::AgentBuilder::new().redirects(0).user_agent(CLIENT_NAME).build();

    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": CLIENT_NAME, "version": CLIENT_VERSION },
        },
    });
    let resp = post(&agent, target, None, None, &init, deadline)?;
    let session = match resp.header("mcp-session-id") {
        Some(s) if is_visible_ascii(s) && s.len() <= 512 => Some(s.to_string()),
        Some(_) => {
            return Err(McpClientError::Upstream(
                "the MCP server sent an invalid Mcp-Session-Id".to_string(),
            ))
        }
        None => None,
    };
    let init_result = read_response(resp, 1, deadline)?;
    // Use the version the server settled on, if it is a plain token.
    let protocol = init_result
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 32
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        })
        .unwrap_or(MCP_PROTOCOL_VERSION)
        .to_string();

    let result = (|| {
        let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        let resp =
            post(&agent, target, session.as_deref(), Some(&protocol), &initialized, deadline)?;
        drop(resp);

        let read = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "resources/read",
            "params": { "uri": uri },
        });
        let resp = post(&agent, target, session.as_deref(), Some(&protocol), &read, deadline)?;
        read_response(resp, 2, deadline)
    })();

    if let Some(session) = session {
        end_session(agent, target.clone(), session, protocol);
    }
    result
}

/// Ends the session (HTTP DELETE, best effort) off the caller's thread.
fn end_session(agent: ureq::Agent, target: McpTarget, session: String, protocol: String) {
    std::thread::spawn(move || {
        let mut req = agent
            .delete(&target.url)
            .timeout(Duration::from_secs(2))
            .set("Mcp-Session-Id", &session)
            .set("MCP-Protocol-Version", &protocol);
        for (k, v) in &target.headers {
            req = req.set(k, v);
        }
        if let Some(token) = &target.bearer_token {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        let _ = req.call();
    });
}

fn is_visible_ascii(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

fn remaining(deadline: Instant) -> Result<Duration, McpClientError> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(McpClientError::Timeout("the MCP server did not answer in time".to_string()))
    } else {
        Ok(left)
    }
}

fn post(
    agent: &ureq::Agent,
    target: &McpTarget,
    session: Option<&str>,
    protocol: Option<&str>,
    body: &Value,
    deadline: Instant,
) -> Result<ureq::Response, McpClientError> {
    let mut req = agent
        .post(&target.url)
        .timeout(remaining(deadline)?)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json, text/event-stream");
    for (k, v) in &target.headers {
        req = req.set(k, v);
    }
    if let Some(token) = &target.bearer_token {
        req = req.set("Authorization", &format!("Bearer {token}"));
    }
    if let Some(session) = session {
        req = req.set("Mcp-Session-Id", session);
    }
    if let Some(protocol) = protocol {
        req = req.set("MCP-Protocol-Version", protocol);
    }
    let method = body.get("method").and_then(Value::as_str).unwrap_or("request");
    match req.send_string(&body.to_string()) {
        Ok(resp) => Ok(resp),
        Err(ureq::Error::Status(code, _)) => Err(McpClientError::Upstream(format!(
            "the MCP server answered `{method}` with HTTP {code}"
        ))),
        Err(ureq::Error::Transport(t)) => Err(transport_error(&t, deadline)),
    }
}

fn transport_error(t: &ureq::Transport, deadline: Instant) -> McpClientError {
    let timed_out =
        std::error::Error::source(t).and_then(|e| e.downcast_ref::<std::io::Error>()).is_some_and(
            |e| matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock),
        );
    if timed_out || Instant::now() + Duration::from_millis(20) >= deadline {
        McpClientError::Timeout("the MCP server did not answer in time".to_string())
    } else {
        McpClientError::Upstream(format!("could not reach the MCP server: {}", t.kind()))
    }
}

fn io_error(e: &std::io::Error, deadline: Instant) -> McpClientError {
    if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)
        || Instant::now() + Duration::from_millis(20) >= deadline
    {
        McpClientError::Timeout("the MCP server did not answer in time".to_string())
    } else {
        McpClientError::Upstream("the MCP server's response was cut off".to_string())
    }
}

/// Reads the JSON-RPC response with `id` from a JSON body or an SSE stream.
fn read_response(
    resp: ureq::Response,
    id: i64,
    deadline: Instant,
) -> Result<Value, McpClientError> {
    let is_sse = resp.content_type().eq_ignore_ascii_case("text/event-stream");
    let reader = resp.into_reader().take(MAX_UPSTREAM_BYTES);
    if is_sse {
        return read_sse_response(BufReader::new(reader), id, deadline);
    }
    let mut body = String::new();
    BufReader::new(reader).read_to_string(&mut body).map_err(|e| io_error(&e, deadline))?;
    let value: Value = serde_json::from_str(&body).map_err(|_| {
        McpClientError::Upstream("the MCP server's response is not JSON-RPC".to_string())
    })?;
    find_response(&value, id).unwrap_or_else(|| {
        Err(McpClientError::Upstream("the MCP server's response has no matching id".to_string()))
    })
}

/// Reads SSE events until one carries the JSON-RPC response with `id`;
/// notifications, server requests and other ids are skipped.
pub(crate) fn read_sse_response(
    mut reader: impl BufRead,
    id: i64,
    deadline: Instant,
) -> Result<Value, McpClientError> {
    let mut data = String::new();
    let mut event = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| io_error(&e, deadline))?;
        let eof = n == 0;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if eof || trimmed.is_empty() {
            if !data.is_empty() && (event.is_empty() || event == "message") {
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    if let Some(found) = find_response(&value, id) {
                        return found;
                    }
                }
            }
            data.clear();
            event.clear();
            if eof {
                return Err(McpClientError::Upstream(
                    "the MCP server's event stream ended without a response".to_string(),
                ));
            }
            continue;
        }
        if trimmed.starts_with(':') {
            continue;
        }
        let (field, value) = match trimmed.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (trimmed, ""),
        };
        match field {
            "data" => {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(value);
            }
            "event" => event = value.to_string(),
            _ => {}
        }
    }
}

/// The response with `id` in a JSON-RPC message or batch, if there is one.
pub(crate) fn find_response(value: &Value, id: i64) -> Option<Result<Value, McpClientError>> {
    match value {
        Value::Array(items) => items.iter().find_map(|v| find_response(v, id)),
        Value::Object(obj) => {
            if obj.get("id").and_then(Value::as_i64) != Some(id)
                || !(obj.contains_key("result") || obj.contains_key("error"))
            {
                return None;
            }
            if let Some(err) = obj.get("error") {
                let code = err.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message =
                    clean_message(err.get("message").and_then(Value::as_str).unwrap_or(""));
                return Some(Err(if code == RESOURCE_NOT_FOUND {
                    McpClientError::NotFound(format!(
                        "the MCP server has no such resource: {message}"
                    ))
                } else {
                    McpClientError::Upstream(format!(
                        "the MCP server returned error {code}: {message}"
                    ))
                }));
            }
            Some(Ok(obj.get("result").cloned().unwrap_or(Value::Null)))
        }
        _ => None,
    }
}

/// An upstream message, cut to 200 characters without control characters, so
/// it can be relayed in an error safely.
fn clean_message(message: &str) -> String {
    message.chars().filter(|c| !c.is_control()).take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    #[test]
    fn finds_the_matching_response_in_batches() {
        let batch = json!([
            { "jsonrpc": "2.0", "method": "notifications/message", "params": {} },
            { "jsonrpc": "2.0", "id": 1, "result": { "x": 1 } },
            { "jsonrpc": "2.0", "id": 2, "result": { "x": 2 } }
        ]);
        assert_eq!(find_response(&batch, 2), Some(Ok(json!({ "x": 2 }))));
        assert_eq!(find_response(&batch, 3), None);
        // A server request reusing the id is not a response.
        assert_eq!(find_response(&json!({ "id": 2, "method": "ping" }), 2), None);
    }

    #[test]
    fn maps_json_rpc_errors() {
        let not_found = json!({ "id": 2, "error": { "code": -32002, "message": "no\nsuch" } });
        assert_eq!(
            find_response(&not_found, 2),
            Some(Err(McpClientError::NotFound(
                "the MCP server has no such resource: nosuch".into()
            )))
        );
        let other = json!({ "id": 2, "error": { "code": -32603, "message": "x".repeat(500) } });
        match find_response(&other, 2) {
            Some(Err(McpClientError::Upstream(m))) => {
                assert!(m.contains("-32603") && m.len() < 300, "{m}")
            }
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn sse_skips_other_events() {
        let stream = concat!(
            ": keepalive\n",
            "event: message\n",
            "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n",
            "event: other\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"wrong\":true}}\n\n",
            "id: 7\r\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":1,\r\n",
            "data: \"result\":{\"ok\":true}}\r\n\r\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"late\":true}}\n\n",
        );
        assert_eq!(read_sse_response(stream.as_bytes(), 1, far()), Ok(json!({ "ok": true })));
        assert_eq!(read_sse_response(stream.as_bytes(), 2, far()), Ok(json!({ "late": true })));
        // A final event without its blank line still counts.
        let unterminated = "data: {\"id\":3,\"result\":{}}";
        assert_eq!(read_sse_response(unterminated.as_bytes(), 3, far()), Ok(json!({})));
        assert!(matches!(
            read_sse_response("data: {}\n\n".as_bytes(), 1, far()),
            Err(McpClientError::Upstream(_))
        ));
    }
}
