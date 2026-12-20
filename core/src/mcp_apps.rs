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

//! MCP App embeds (`UIScreen.mcp_app_embeds`, `<McpApp>`): what every native client shares.
//!
//! `upb_parser::apply_serialized_layout` clears the screen-level fields before it publishes the
//! render tree, so the screen's embeds are copied out first ([`specs_from_embeds`]) and installed
//! on the viewport (and kept with a cached template archetype), like the lifecycle scopes.
//!
//! The core owns everything that does not need the platform (contracts C3 / C4 of the MCP Apps
//! plan): the embed table, CEL evaluation of each embed's URI / input / result expressions, the
//! check of a resolver's answer ([`validate_resolution`]), and the host side of the SEP-1865
//! JSON-RPC bridge ([`AetherHostState::mcp_app_handle_message`]) with its per-document session
//! (initialized, ready, what was last sent). The platforms (Android `WebView`, iOS `WKWebView`)
//! keep what needs them: the network request to the resolver, the web view itself (always
//! JavaScript-only, no file / content access, an opaque origin), timers, writing the slot state,
//! and dispatching the actions the core hands back -- each already carrying its `$event` in
//! `Action.row_scope`, so it runs through the normal action dispatcher.
//!
//! Wire formats (cursor encoding of `cursor_codec.rs`), each read by Android
//! (`McpAppHost.kt`) and iOS (`McpAppHost.swift`):
//!
//! ```text
//! mcp_app_embeds:      i32 count, count x { str id, str server, str display_mode }
//! mcp_app_actions:     i32 n, n x write_action
//! mcp_app_validate_resolution: bool ok, str url, str html, str allow, str error, str kind
//! mcp_app_validate_resolution_with_accept:
//!                      bool ok, str format, str url, str html, bytes pb_bytes, str allow,
//!                      bool trusted, bool prefers_border, i32 n_connect, n_connect x str,
//!                      str error, str kind
//! handle_message:      str reply, i32 n, n x write_action, str tool_call_id, str event,
//!                      f64 height (-1: none), str open_url, bool became_ready
//! notifications:       i32 n, n x str message
//! guest_requests:      i32 n, n x { str callback_id, str message }
//! ```

use crate::ast_evaluator::{AstEvaluator, EvaluatedValue};
use crate::cursor_codec::{write_action, write_bool, write_bytes, write_f64, write_i32, write_str};
use crate::{layout_proto, AetherHostState, LockRecover, ProtoExpr, StateStore};
use std::collections::HashMap;
use std::sync::Arc;

/// The SEP-1865 protocol version the host speaks.
pub const MCP_APP_PROTOCOL_VERSION: &str = "2026-01-26";
/// The reserved, client-owned state prefix of embed slot state.
pub const MCP_APPS_STATE_PREFIX: &str = "mcp_apps.";
/// How long a loaded app has to send `ui/initialize` (contract C3, kind `handshake`).
pub const MCP_APP_HANDSHAKE_TIMEOUT_MS: i64 = 10_000;
/// The Aether server's resolver endpoint (contract C2).
pub const MCP_APP_RESOLVE_PATH: &str = "/_aether/api/v1/mcp_apps/resolve";
/// The tallest frame an app may ask for, in dp.
pub const MCP_APP_MAX_HEIGHT: f64 = 20_000.0;
/// The largest message from an app the bridge parses.
pub const MCP_APP_MAX_MESSAGE_BYTES: usize = 1 << 20;
/// Maximum size of an inline `.pb` MCP App payload accepted from a resolver (4 MiB).
pub const MCP_APP_MAX_PB_BYTES: usize = 4 << 20;
const MAX_CONNECT_DOMAINS: usize = 64;
const MAX_CONNECT_DOMAIN_LEN: usize = 256;

/// Whether `key` addresses the guest-side `mcp` / `mcp.*` state namespace.
pub fn is_read_only_mcp_guest_state_key(key: &str) -> bool {
    key == "mcp" || key.starts_with("mcp.")
}

/// Whether `key` addresses either the guest `mcp.*` or host `mcp_apps.*` reserved namespace.
pub fn is_read_only_mcp_state_key(key: &str) -> bool {
    is_read_only_mcp_guest_state_key(key)
        || key == "mcp_apps"
        || key.starts_with(MCP_APPS_STATE_PREFIX)
}

const RPC_INVALID_REQUEST: i64 = -32600;
const RPC_METHOD_NOT_FOUND: i64 = -32601;
const RPC_INVALID_PARAMS: i64 = -32602;
const RPC_PARSE_ERROR: i64 = -32700;

/// Whether `id` is a valid embed id (`[A-Za-z0-9_-]+`).
pub fn is_valid_embed_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// One `McpAppEmbed`, copied out of a parsed screen.
#[derive(Clone, Debug)]
pub struct McpAppEmbedSpec {
    pub id: String,
    pub server: String,
    /// The literal `ui://` URI; empty when the URI is an expression.
    pub resource_uri: String,
    pub resource_uri_expr: Option<ProtoExpr>,
    pub input_expr: Option<ProtoExpr>,
    pub result_expr: Option<ProtoExpr>,
    pub tool_call_result_expr: Option<ProtoExpr>,
    /// `"inline"`, `"pip"` or `"fullscreen"`.
    pub display_mode: &'static str,
    /// Negotiated `accept` query token (`"aether"`, `"html"`, or `"aether,html"`).
    pub accept: &'static str,
    /// Initial `mcp_apps.<id>.format` value seeded before resolution (`"aether"` or `"html"`).
    pub initial_format: &'static str,
    /// `McpAppEmbed.actions`, in order (the first per trigger runs).
    pub actions: Vec<layout_proto::Action>,
}

impl McpAppEmbedSpec {
    /// Copies one embed out of a parsed screen; `None` for an invalid id or no URI.
    pub fn from_proto(embed: layout_proto::McpAppEmbedView<'_>) -> Option<Self> {
        let id = embed.id().to_str().unwrap_or_default();
        if !is_valid_embed_id(id) {
            return None;
        }
        let resource_uri_expr =
            embed.has_resource_uri_expr().then(|| embed.resource_uri_expr().to_owned());
        let resource_uri = embed.resource_uri().to_str().unwrap_or_default().to_string();
        if resource_uri.is_empty() && resource_uri_expr.is_none() {
            return None;
        }
        let (accept, initial_format) = match embed.static_format() {
            layout_proto::McpAppFormat::AetherPb => ("aether", "aether"),
            layout_proto::McpAppFormat::Html => ("html", "html"),
            _ => {
                let has_aether = embed
                    .accepted_formats()
                    .iter()
                    .any(|f| f == layout_proto::McpAppFormat::AetherPb);
                let has_html =
                    embed.accepted_formats().iter().any(|f| f == layout_proto::McpAppFormat::Html);
                match (has_aether, has_html) {
                    (true, false) => ("aether", "aether"),
                    (true, true) => ("aether,html", "aether"),
                    _ => ("html", "html"),
                }
            }
        };
        Some(Self {
            id: id.to_string(),
            server: embed.server().to_str().unwrap_or_default().to_string(),
            resource_uri,
            resource_uri_expr,
            input_expr: embed.has_input_expr().then(|| embed.input_expr().to_owned()),
            result_expr: embed.has_result_expr().then(|| embed.result_expr().to_owned()),
            tool_call_result_expr: embed
                .has_tool_call_result_expr()
                .then(|| embed.tool_call_result_expr().to_owned()),
            display_mode: match embed.display_mode() {
                layout_proto::McpAppDisplayMode::Pip => "pip",
                layout_proto::McpAppDisplayMode::Fullscreen => "fullscreen",
                _ => "inline",
            },
            accept,
            initial_format,
            actions: embed.actions().iter().map(|a| a.to_owned()).collect(),
        })
    }

    /// The first action for `trigger`.
    pub fn action(&self, trigger: &str) -> Option<&layout_proto::Action> {
        self.actions.iter().find(|a| a.trigger().to_str().unwrap_or_default() == trigger)
    }
}

/// Copies a screen's embed table (invalid embeds and repeated ids dropped).
pub fn specs_from_embeds<'a>(
    embeds: impl IntoIterator<Item = layout_proto::McpAppEmbedView<'a>>,
) -> Arc<Vec<McpAppEmbedSpec>> {
    let mut out: Vec<McpAppEmbedSpec> = Vec::new();
    for spec in embeds.into_iter().filter_map(McpAppEmbedSpec::from_proto) {
        if !out.iter().any(|s| s.id == spec.id) {
            out.push(spec);
        }
    }
    Arc::new(out)
}

/// What the bridge knows about the document an embed's web view shows.
#[derive(Default, Debug)]
struct Session {
    initialized: bool,
    ready: bool,
    last_input: Option<String>,
    last_result: Option<String>,
    last_theme: Option<String>,
    next_request: u64,
}

/// The embeds of the screen a viewport shows, and one bridge session per embed.
#[derive(Default)]
pub struct McpAppState {
    specs: Arc<Vec<McpAppEmbedSpec>>,
    sessions: HashMap<String, Session>,
}

impl McpAppState {
    fn spec(&self, id: &str) -> Option<&McpAppEmbedSpec> {
        self.specs.iter().find(|s| s.id == id)
    }
}

/// `value` as JSON, or `None` when it is null (nothing to send).
fn evaluate_json(
    store: &Arc<StateStore>,
    expr: Option<&ProtoExpr>,
    event: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    let expr = expr?;
    let mut evaluator = AstEvaluator::new(Arc::clone(store));
    if let Some(event) = event {
        evaluator.set_local_variable("$event".to_string(), EvaluatedValue::from_json(event));
    }
    match evaluator.evaluate(expr) {
        Ok(v) => Some(v.to_json_value()).filter(|v| !v.is_null()),
        Err(err) => {
            aether_warn!("[Aether McpApp] expression failed: {}", err);
            None
        }
    }
}

/// Seeds every embed's slot state (`mcp_apps.<id>.status = "loading"`, `.format =
/// spec.initial_format`) where the store has no value yet, so the initial content branch of a
/// `HOST` layout passes its guard from the first frame, as on the web.
pub fn seed_slot_state(store: &StateStore, specs: &[McpAppEmbedSpec]) {
    for spec in specs {
        for (field, value) in [("status", "loading"), ("format", spec.initial_format)] {
            let key = format!("{MCP_APPS_STATE_PREFIX}{}.{field}", spec.id);
            if store.get_state(key.clone()).is_none() {
                store.set_state(key, value.to_string());
            }
        }
    }
}

/// `action` with `$event` bound in its `row_scope` (STATE_SEMANTICS.md §10).
pub fn action_with_event(
    action: &layout_proto::Action,
    event: &serde_json::Value,
) -> layout_proto::Action {
    let mut out = action.clone();
    let mut scope = if action.has_row_scope() {
        action.row_scope().to_owned()
    } else {
        layout_proto::LiteralStruct::new()
    };
    scope.fields_mut().insert("$event", aether_literal_json::json_to_literal_value(event));
    out.set_row_scope(scope);
    out
}

/// A `result_expr` value as a CallToolResult-shaped object.
pub fn tool_result_params(value: &serde_json::Value) -> serde_json::Value {
    if let Some(obj) = value.as_object() {
        if obj.get("content").is_some_and(|c| c.is_array()) || obj.contains_key("structuredContent")
        {
            return value.clone();
        }
    }
    let text = match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut out = serde_json::json!({"content": [{"type": "text", "text": text}]});
    if value.is_object() {
        out["structuredContent"] = value.clone();
    }
    out
}

/// Permissions-Policy names of SEP-1865 `_meta.ui.permissions`.
fn permission_feature(name: &str) -> Option<&'static str> {
    match name {
        "camera" => Some("camera"),
        "microphone" => Some("microphone"),
        "geolocation" => Some("geolocation"),
        "clipboardWrite" => Some("clipboard-write"),
        _ => None,
    }
}

/// The permissions a trusted embed may use (`; `-separated Permissions-Policy names); empty for an
/// untrusted embed. Unknown names are denied.
pub fn allow_list(permissions: Option<&serde_json::Value>, trusted: bool) -> String {
    if !trusted {
        return String::new();
    }
    let mut out: Vec<&'static str> = Vec::new();
    for p in permissions.and_then(|p| p.as_array()).into_iter().flatten() {
        if let Some(f) = p.as_str().and_then(permission_feature) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out.join("; ")
}

/// `url` resolved against `base` when the result is http(s).
pub fn http_url(url: &str, base: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(|c| c.is_control()) {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(url.to_string());
    }
    if url.contains(':') && !url.starts_with('/') {
        // Any other scheme (`javascript:`, `data:`, `file:`, ...).
        let scheme_end = url.find(':').unwrap_or(0);
        if url[..scheme_end].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
            return None;
        }
    }
    let base_lower = base.to_ascii_lowercase();
    if !(base_lower.starts_with("https://") || base_lower.starts_with("http://")) {
        return None;
    }
    let after_scheme = base.find("://").map(|i| i + 3)?;
    let origin_end = base[after_scheme..].find('/').map(|i| i + after_scheme).unwrap_or(base.len());
    let origin = &base[..origin_end];
    if let Some(rest) = url.strip_prefix("//") {
        let scheme = &base[..after_scheme - 3];
        return Some(format!("{scheme}://{rest}"));
    }
    if url.starts_with('/') {
        return Some(format!("{origin}{url}"));
    }
    // A relative path: against the base's directory.
    let path_end = base[origin_end..].rfind('/').map(|i| i + origin_end + 1);
    let dir = path_end.map(|e| &base[..e]).unwrap_or(origin);
    Some(if dir.ends_with('/') { format!("{dir}{url}") } else { format!("{dir}/{url}") })
}

/// [`resolve_request_url`], empty when `base_url` is not http(s).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn mcp_app_resolve_request_url(base_url: String, uri: String, server: String) -> String {
    resolve_request_url(&base_url, &uri, &server).unwrap_or_default()
}

/// [`resolve_request_url_with_accept`], empty when `base_url` is not http(s).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn mcp_app_resolve_request_url_with_accept(
    base_url: String,
    uri: String,
    server: String,
    accept: String,
) -> String {
    resolve_request_url_with_accept(&base_url, &uri, &server, &accept).unwrap_or_default()
}

fn canonical_accept(accept: &str) -> (&'static str, bool, bool) {
    let mut aether = false;
    let mut html = false;
    for part in accept.split(',') {
        match part.trim().to_ascii_lowercase().as_str() {
            "aether" => aether = true,
            "html" => html = true,
            "auto" => {
                aether = true;
                html = true;
            }
            _ => {}
        }
    }
    match (aether, html) {
        (true, false) => ("aether", true, false),
        (true, true) => ("aether,html", true, true),
        _ => ("html", false, true),
    }
}

/// The resolver URL of an embed on a screen loaded from `base_url` (contract C2).
pub fn resolve_request_url(base_url: &str, uri: &str, server: &str) -> Option<String> {
    resolve_request_url_with_accept(base_url, uri, server, "html")
}

/// The resolver URL of an embed on a screen loaded from `base_url` with format negotiation
/// (`accept`: `"aether"`, `"html"`, or `"aether,html"`).
pub fn resolve_request_url_with_accept(
    base_url: &str,
    uri: &str,
    server: &str,
    accept: &str,
) -> Option<String> {
    let (accept_param, _, _) = canonical_accept(accept);
    let mut query = format!("uri={}", percent_encode(uri));
    if !server.is_empty() {
        query.push_str("&server=");
        query.push_str(&percent_encode(server));
    }
    query.push_str("&accept=");
    query.push_str(accept_param);
    http_url(&format!("{MCP_APP_RESOLVE_PATH}?{query}"), base_url)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A checked resolution: what a web view loads.
#[derive(Debug, PartialEq, Eq)]
pub struct CheckedResolution {
    pub url: String,
    pub html: String,
    pub allow: String,
    pub trusted: bool,
}

/// Extended checked resolution supporting both HTML (`format == "html"`) and native Aether `.pb`
/// (`format == "aether"`) MCP App embeds.
#[derive(Debug, PartialEq, Eq)]
pub struct CheckedResolutionExt {
    pub format: &'static str,
    pub url: String,
    pub html: String,
    pub pb_bytes: Vec<u8>,
    pub allow: String,
    pub trusted: bool,
    pub prefers_border: bool,
    pub connect_domains: Vec<String>,
}

/// An embed failure: its message and contract kind.
#[derive(Debug, PartialEq, Eq)]
pub struct McpAppFailure {
    pub message: String,
    pub kind: &'static str,
}

fn failure(message: impl Into<String>, kind: &'static str) -> McpAppFailure {
    McpAppFailure { message: message.into(), kind }
}

fn known_kind(kind: Option<&str>) -> &'static str {
    match kind {
        Some("format") => "format",
        Some("policy") => "policy",
        Some("handshake") => "handshake",
        Some("crashed") => "crashed",
        Some("render") => "render",
        _ => "resolve",
    }
}

/// Whether `token` is a safe W3C CSP3 host-source (`[scheme://][*.]host[:port][/path]`).
pub fn is_safe_connect_domain_token(token: &str) -> bool {
    if token.is_empty() || token.len() > MAX_CONNECT_DOMAIN_LEN || !token.is_ascii() {
        return false;
    }
    let rest = match token.split_once("://") {
        Some((scheme, rest)) => {
            if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "ws" | "wss") {
                return false;
            }
            rest
        }
        None => token,
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~/%".contains(&b)) {
        return false;
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((addr, after)) = v6.split_once(']') else {
            return false;
        };
        if addr.is_empty() || !addr.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return false;
        }
        match after {
            "" => ("[v6]", None),
            p => match p.strip_prefix(':') {
                Some(port) => ("[v6]", Some(port)),
                None => return false,
            },
        }
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    if let Some(port) = port {
        if !(port == "*"
            || (!port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())))
        {
            return false;
        }
    }
    if host == "[v6]" {
        return true;
    }
    let labels = host.strip_prefix("*.").unwrap_or(host);
    !labels.is_empty()
        && labels.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

fn sanitize_connect_domains(value: Option<&serde_json::Value>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(items) = value.and_then(|v| v.as_array()) else {
        return out;
    };
    for item in items {
        let Some(tok) = item.as_str().map(str::trim) else {
            continue;
        };
        if is_safe_connect_domain_token(tok) && !out.iter().any(|d| d == tok) {
            out.push(tok.to_string());
            if out.len() == MAX_CONNECT_DOMAINS {
                break;
            }
        }
    }
    out
}

/// Checks whether an outbound `http(s)` request `url` is permitted by W3C CSP3 `connectDomains`.
/// Default-denies when `connect_domains` is empty.
pub fn check_connect_url(url: &str, connect_domains: &[String]) -> bool {
    if connect_domains.is_empty() {
        return false;
    }
    let url = url.trim();
    if url.is_empty()
        || url.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'\\')
    {
        return false;
    }
    let (target_scheme, after_scheme) = match url.split_once("://") {
        Some((s, rest)) => {
            let lower = s.to_ascii_lowercase();
            if lower != "http" && lower != "https" {
                return false;
            }
            (lower, rest)
        }
        None => return false,
    };
    let auth_end = after_scheme.find(&['/', '?', '#'][..]).unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let rest_after_auth = &after_scheme[auth_end..];
    let raw_path = match rest_after_auth.find(&['?', '#'][..]) {
        Some(i) => &rest_after_auth[..i],
        None => rest_after_auth,
    };
    let target_path = if raw_path.is_empty() { "/" } else { raw_path };

    let default_port: u16 = if target_scheme == "https" { 443 } else { 80 };
    let (target_host, target_port): (String, u16) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((addr, after)) = v6.split_once(']') else {
            return false;
        };
        if addr.is_empty() {
            return false;
        }
        let port = match after {
            "" => default_port,
            p => match p.strip_prefix(':').and_then(|s| s.parse::<u16>().ok()) {
                Some(n) if n > 0 => n,
                _ => return false,
            },
        };
        (format!("[{}]", addr.to_ascii_lowercase()), port)
    } else {
        match authority.split_once(':') {
            Some((h, p)) => {
                if h.is_empty() || p.contains(':') {
                    return false;
                }
                let Ok(n) = p.parse::<u16>() else {
                    return false;
                };
                if n == 0 {
                    return false;
                }
                (h.to_ascii_lowercase(), n)
            }
            None => (authority.to_ascii_lowercase(), default_port),
        }
    };

    for raw_entry in connect_domains {
        let entry = raw_entry.trim();
        if !is_safe_connect_domain_token(entry) {
            continue;
        }
        let (entry_scheme, rest) = match entry.split_once("://") {
            Some((s, r)) => (Some(s.to_ascii_lowercase()), r),
            None => (None, entry),
        };
        let scheme_ok = match entry_scheme.as_deref() {
            Some("https") => target_scheme == "https",
            Some("http") => target_scheme == "http" || target_scheme == "https",
            None => true,
            _ => false,
        };
        if !scheme_ok {
            continue;
        }
        let (entry_auth, entry_path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let (entry_host, entry_port) = if let Some(v6) = entry_auth.strip_prefix('[') {
            let Some((addr, after)) = v6.split_once(']') else {
                continue;
            };
            (format!("[{}]", addr.to_ascii_lowercase()), after.strip_prefix(':'))
        } else {
            match entry_auth.split_once(':') {
                Some((h, p)) => (h.to_ascii_lowercase(), Some(p)),
                None => (entry_auth.to_ascii_lowercase(), None),
            }
        };
        let host_ok = if let Some(suffix_no_dot) = entry_host.strip_prefix("*.") {
            let suffix = format!(".{suffix_no_dot}");
            target_host.len() > suffix.len() && target_host.ends_with(&suffix)
        } else {
            target_host == entry_host
        };
        if !host_ok {
            continue;
        }
        let port_ok = match entry_port {
            Some("*") => true,
            Some(p) => p.parse::<u16>() == Ok(target_port),
            None => match entry_scheme.as_deref() {
                Some("https") => target_port == 443,
                Some("http") => {
                    target_port == 80 || (target_scheme == "https" && target_port == 443)
                }
                _ => target_port == default_port,
            },
        };
        if !port_ok {
            continue;
        }
        let path_ok = if entry_path.is_empty() || entry_path == "/" {
            true
        } else if entry_path.ends_with('/') {
            target_path.starts_with(entry_path)
        } else {
            target_path == entry_path
        };
        if path_ok {
            return true;
        }
    }
    false
}

/// UniFFI export of [`check_connect_url`].
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn mcp_app_check_connect_url(url: String, connect_domains: Vec<String>) -> bool {
    check_connect_url(&url, &connect_domains)
}

/// Checks a resolver's answer (`body`, the C2 resolve JSON or its error JSON; `status` the HTTP
/// status, 200 for a host function). HTML only; a URL must be http(s) (relative URLs resolve
/// against `base_url`); a host-function answer is never trusted.
pub fn check_resolution(
    body: &str,
    status: i32,
    base_url: &str,
    from_host_function: bool,
) -> Result<CheckedResolution, McpAppFailure> {
    let r = check_resolution_with_accept(body, status, base_url, from_host_function, "html")?;
    Ok(CheckedResolution { url: r.url, html: r.html, allow: r.allow, trusted: r.trusted })
}

/// Checks a resolver's answer against `accept` (`"html"`, `"aether"`, or `"aether,html"`).
pub fn check_resolution_with_accept(
    body: &str,
    status: i32,
    base_url: &str,
    from_host_function: bool,
    accept: &str,
) -> Result<CheckedResolutionExt, McpAppFailure> {
    let (accept_desc, accepts_aether, accepts_html) = canonical_accept(accept);
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let obj = parsed.as_ref().and_then(|v| v.as_object());
    if let Some(err) = obj.and_then(|o| o.get("error")).and_then(|e| e.as_str()) {
        return Err(failure(
            err,
            known_kind(obj.and_then(|o| o.get("kind")).and_then(|k| k.as_str())),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(failure(format!("The resolver answered HTTP {status}."), "resolve"));
    }
    let Some(obj) = obj else {
        return Err(failure("The resolver returned no resolution.", "resolve"));
    };
    let format = obj.get("format").and_then(|f| f.as_str()).unwrap_or_default();
    let trusted = !from_host_function && obj.get("trusted").and_then(|t| t.as_bool()) == Some(true);
    let meta = obj.get("meta");
    let prefers_border = meta
        .and_then(|m| m.get("prefersBorder"))
        .or_else(|| obj.get("prefersBorder"))
        .and_then(|b| b.as_bool())
        == Some(true);
    let connect_domains = sanitize_connect_domains(
        meta.and_then(|m| m.get("csp"))
            .or_else(|| obj.get("csp"))
            .and_then(|c| c.get("connectDomains")),
    );

    match format {
        "html" if accepts_html => {
            let allow = allow_list(meta.and_then(|m| m.get("permissions")), trusted);
            let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or_default();
            if !url.is_empty() {
                let Some(url) = http_url(url, base_url) else {
                    return Err(failure("The embed URL is not an http(s) URL.", "policy"));
                };
                return Ok(CheckedResolutionExt {
                    format: "html",
                    url,
                    html: String::new(),
                    pb_bytes: Vec::new(),
                    allow,
                    trusted,
                    prefers_border,
                    connect_domains,
                });
            }
            let html = obj.get("html").and_then(|h| h.as_str()).unwrap_or_default();
            if !html.is_empty() {
                return Ok(CheckedResolutionExt {
                    format: "html",
                    url: String::new(),
                    html: html.to_string(),
                    pb_bytes: Vec::new(),
                    allow,
                    trusted,
                    prefers_border,
                    connect_domains,
                });
            }
            Err(failure("The resolution has neither a url nor html.", "resolve"))
        }
        "aether" if accepts_aether => {
            let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or_default();
            if !url.is_empty() {
                let Some(url) = http_url(url, base_url) else {
                    return Err(failure("The embed URL is not an http(s) URL.", "policy"));
                };
                return Ok(CheckedResolutionExt {
                    format: "aether",
                    url,
                    html: String::new(),
                    pb_bytes: Vec::new(),
                    allow: String::new(),
                    trusted,
                    prefers_border,
                    connect_domains,
                });
            }
            let blob = obj
                .get("blob")
                .or_else(|| obj.get("pb"))
                .and_then(|b| b.as_str())
                .unwrap_or_default()
                .trim();
            if !blob.is_empty() {
                let Ok(pb_bytes) = crate::entity_arena::base64_decode(blob) else {
                    return Err(failure("The resolution's `blob` is not valid base64.", "resolve"));
                };
                if pb_bytes.is_empty() {
                    return Err(failure("The resolution's `blob` is empty.", "resolve"));
                }
                if pb_bytes.len() > MCP_APP_MAX_PB_BYTES {
                    return Err(failure(
                        "The resolution's `.pb` payload exceeds 4 MiB.",
                        "resolve",
                    ));
                }
                return Ok(CheckedResolutionExt {
                    format: "aether",
                    url: String::new(),
                    html: String::new(),
                    pb_bytes,
                    allow: String::new(),
                    trusted,
                    prefers_border,
                    connect_domains,
                });
            }
            Err(failure("The resolution has neither a url nor a `.pb` blob.", "resolve"))
        }
        _ => Err(failure(
            format!("Unsupported embed format {format:?}; this embed accepts {accept_desc:?}."),
            "format",
        )),
    }
}

/// [`check_resolution`] in the cursor format of the module docs.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn mcp_app_validate_resolution(
    body: String,
    status: i32,
    base_url: String,
    from_host_function: bool,
) -> Vec<u8> {
    let mut buf = Vec::new();
    match check_resolution(&body, status, &base_url, from_host_function) {
        Ok(r) => {
            write_bool(&mut buf, true);
            write_str(&mut buf, r.url.as_bytes());
            write_str(&mut buf, r.html.as_bytes());
            write_str(&mut buf, r.allow.as_bytes());
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
        }
        Err(f) => {
            write_bool(&mut buf, false);
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
            write_str(&mut buf, f.message.as_bytes());
            write_str(&mut buf, f.kind.as_bytes());
        }
    }
    buf
}

/// [`check_resolution_with_accept`] in the cursor format of the module docs.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn mcp_app_validate_resolution_with_accept(
    body: String,
    status: i32,
    base_url: String,
    from_host_function: bool,
    accept: String,
) -> Vec<u8> {
    let mut buf = Vec::new();
    match check_resolution_with_accept(&body, status, &base_url, from_host_function, &accept) {
        Ok(r) => {
            write_bool(&mut buf, true);
            write_str(&mut buf, r.format.as_bytes());
            write_str(&mut buf, r.url.as_bytes());
            write_str(&mut buf, r.html.as_bytes());
            write_bytes(&mut buf, &r.pb_bytes);
            write_str(&mut buf, r.allow.as_bytes());
            write_bool(&mut buf, r.trusted);
            write_bool(&mut buf, r.prefers_border);
            write_i32(&mut buf, r.connect_domains.len() as i32);
            for d in &r.connect_domains {
                write_str(&mut buf, d.as_bytes());
            }
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
        }
        Err(f) => {
            write_bool(&mut buf, false);
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
            write_str(&mut buf, b"");
            write_bytes(&mut buf, &[]);
            write_str(&mut buf, b"");
            write_bool(&mut buf, false);
            write_bool(&mut buf, false);
            write_i32(&mut buf, 0);
            write_str(&mut buf, f.message.as_bytes());
            write_str(&mut buf, f.kind.as_bytes());
        }
    }
    buf
}

/// What the platform does with one message from an app.
#[derive(Debug, Default)]
pub struct BridgeOutcome {
    /// The JSON-RPC message to post back; empty for none.
    pub reply: String,
    /// The actions to dispatch, in order, each with `$event` bound.
    pub actions: Vec<layout_proto::Action>,
    /// For `tools/call`: the request id (JSON), whose reply comes from
    /// [`AetherHostState::mcp_app_complete_tool_call`] once `actions` ran.
    pub tool_call_id: String,
    /// The `$event` of `actions` (JSON), for `mcp_app_complete_tool_call`.
    pub event: String,
    /// The height the app asked for, in dp; negative for none.
    pub height: f64,
    /// An http(s) URL to open in a new browsing context; empty for none.
    pub open_url: String,
    /// The app just finished its handshake: send the pending notifications.
    pub became_ready: bool,
}

impl BridgeOutcome {
    fn none() -> Self {
        Self { height: -1.0, ..Self::default() }
    }

    /// Whether there is nothing to do.
    pub fn is_noop(&self) -> bool {
        self.reply.is_empty()
            && self.actions.is_empty()
            && self.tool_call_id.is_empty()
            && self.height < 0.0
            && self.open_url.is_empty()
            && !self.became_ready
    }

    /// The cursor format of the module docs.
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        write_str(&mut buf, self.reply.as_bytes());
        write_i32(&mut buf, self.actions.len() as i32);
        for a in &self.actions {
            write_action(&mut buf, a.as_view());
        }
        write_str(&mut buf, self.tool_call_id.as_bytes());
        write_str(&mut buf, self.event.as_bytes());
        write_f64(&mut buf, self.height);
        write_str(&mut buf, self.open_url.as_bytes());
        write_bool(&mut buf, self.became_ready);
        buf
    }
}

fn rpc_result(id: &serde_json::Value, result: serde_json::Value) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

fn rpc_error(id: &serde_json::Value, code: i64, message: &str) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
        .to_string()
}

fn notification(method: &str, params: serde_json::Value) -> String {
    serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

fn host_context(spec: &McpAppEmbedSpec, theme: &str) -> serde_json::Value {
    serde_json::json!({
        "theme": if theme == "dark" { "dark" } else { "light" },
        "displayMode": spec.display_mode,
        "availableDisplayModes": ["inline"],
        "styles": {"variables": {}},
    })
}

/// One queued outbound JSON-RPC message emitted by `Aether.mcpApp.*` inside a native `.pb` guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAppGuestRequest {
    /// Boa `_aether_callbacks` id for requests; empty string for notifications
    /// (`requestTeardown`).
    pub callback_id: String,
    /// Complete JSON-RPC 2.0 request or notification string.
    pub message: String,
}

/// Guest isolation & SEP-1865 bridge state attached to an isolated child `StateStore` mounting a
/// native `.pb` `<McpApp>`.
#[derive(Clone, Debug)]
pub struct McpAppGuestContext {
    pub embed_id: String,
    pub namespace: String,
    pub trusted: bool,
    pub connect_domains: Vec<String>,
    pub pending_requests: Vec<McpAppGuestRequest>,
}

impl McpAppGuestContext {
    pub(crate) fn fork_without_pending(&self) -> Self {
        Self {
            embed_id: self.embed_id.clone(),
            namespace: self.namespace.clone(),
            trusted: self.trusted,
            connect_domains: self.connect_domains.clone(),
            pending_requests: Vec::new(),
        }
    }
}

fn publish_mcp_guest_snapshot(
    guest_store: &StateStore,
    active: bool,
    is_streaming: bool,
    cancelled: bool,
    host_context_val: EvaluatedValue,
    input_val: EvaluatedValue,
    result_val: EvaluatedValue,
) {
    let theme_str = match &host_context_val {
        EvaluatedValue::Object(m) => match m.get("theme") {
            Some(EvaluatedValue::String(s)) if s == "dark" => "dark",
            _ => "light",
        },
        _ => "light",
    };
    let mut mcp_map = HashMap::with_capacity(6);
    mcp_map.insert("active".to_string(), EvaluatedValue::Boolean(active));
    mcp_map.insert("isStreaming".to_string(), EvaluatedValue::Boolean(is_streaming));
    mcp_map.insert("cancelled".to_string(), EvaluatedValue::Boolean(cancelled));
    mcp_map.insert("hostContext".to_string(), host_context_val.clone());
    mcp_map.insert("input".to_string(), input_val.clone());
    mcp_map.insert("result".to_string(), result_val.clone());

    let was_batching = guest_store.batching.load(std::sync::atomic::Ordering::SeqCst);
    if !was_batching {
        guest_store.begin_batch();
    }
    guest_store.set_evaluated_state_internal(
        "sys.theme".to_string(),
        EvaluatedValue::String(theme_str.to_string()),
    );
    guest_store.set_evaluated_state_internal("mcp".to_string(), EvaluatedValue::Object(mcp_map));
    guest_store
        .set_evaluated_state_internal("mcp.active".to_string(), EvaluatedValue::Boolean(active));
    guest_store.set_evaluated_state_internal(
        "mcp.isStreaming".to_string(),
        EvaluatedValue::Boolean(is_streaming),
    );
    guest_store.set_evaluated_state_internal(
        "mcp.cancelled".to_string(),
        EvaluatedValue::Boolean(cancelled),
    );
    guest_store.set_evaluated_state_internal("mcp.hostContext".to_string(), host_context_val);
    guest_store.set_evaluated_state_internal("mcp.input".to_string(), input_val);
    guest_store.set_evaluated_state_internal("mcp.result".to_string(), result_val);
    if !was_batching {
        guest_store.commit_batch();
    }
}

impl StateStore {
    #[cfg_attr(not(feature = "boa_scripting"), allow(dead_code))]
    pub(crate) fn is_mcp_app_guest(&self) -> bool {
        self.mcp_app_guest.lock_recover().is_some()
    }

    #[cfg_attr(not(feature = "boa_scripting"), allow(dead_code))]
    pub(crate) fn mcp_app_guest_realm(&self) -> Option<(String, bool)> {
        self.mcp_app_guest.lock_recover().as_ref().map(|ctx| (ctx.namespace.clone(), ctx.trusted))
    }

    #[cfg_attr(not(feature = "boa_scripting"), allow(dead_code))]
    pub(crate) fn mcp_app_enqueue_guest_request(
        &self,
        callback_id: String,
        message: String,
    ) -> bool {
        if message.len() > MCP_APP_MAX_MESSAGE_BYTES {
            return false;
        }
        let mut guard = self.mcp_app_guest.lock_recover();
        let Some(ctx) = guard.as_mut() else {
            return false;
        };
        if ctx.pending_requests.len() >= crate::constants::SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
            return false;
        }
        ctx.pending_requests.push(McpAppGuestRequest { callback_id, message });
        true
    }

    pub(crate) fn mcp_app_mark_inactive(&self) {
        let host_ctx = self
            .get_evaluated_state("mcp.hostContext")
            .map(|v| (*v).clone())
            .unwrap_or_else(|| EvaluatedValue::Object(HashMap::new()));
        let input_val = self
            .get_evaluated_state("mcp.input")
            .map(|v| (*v).clone())
            .unwrap_or_else(|| EvaluatedValue::Object(HashMap::new()));
        let result_val = self
            .get_evaluated_state("mcp.result")
            .map(|v| (*v).clone())
            .unwrap_or_else(|| EvaluatedValue::Object(HashMap::new()));
        publish_mcp_guest_snapshot(self, false, false, false, host_ctx, input_val, result_val);
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl StateStore {
    /// Returns whether `url` is allowed for an outbound network request on this store:
    /// always `true` for regular routes and trusted MCP App guests; checked against the embed's
    /// sanitized `connectDomains` (default-deny when empty) for untrusted MCP App guests.
    pub fn mcp_app_is_connect_allowed(&self, url: String) -> bool {
        let guard = self.mcp_app_guest.lock_recover();
        let Some(ctx) = guard.as_ref() else {
            return true;
        };
        if ctx.trusted {
            return true;
        }
        check_connect_url(&url, &ctx.connect_domains)
    }

    /// Drains queued `Aether.mcpApp.*` JSON-RPC requests/notifications from a native `.pb` guest
    /// store (`i32 n, n x { str callback_id, str message }`). Returns an empty buffer when none
    /// are queued.
    pub fn mcp_app_drain_guest_requests(&self) -> Vec<u8> {
        let drained = {
            let mut guard = self.mcp_app_guest.lock_recover();
            let Some(ctx) = guard.as_mut() else {
                return Vec::new();
            };
            if ctx.pending_requests.is_empty() {
                return Vec::new();
            }
            std::mem::take(&mut ctx.pending_requests)
        };
        let mut buf = Vec::new();
        write_i32(&mut buf, drained.len() as i32);
        for req in &drained {
            write_str(&mut buf, req.callback_id.as_bytes());
            write_str(&mut buf, req.message.as_bytes());
        }
        buf
    }
}

impl AetherHostState {
    /// Takes a new screen's embeds; every bridge session starts over.
    pub(crate) fn install_mcp_app_embeds(&self, specs: Arc<Vec<McpAppEmbedSpec>>) {
        let mut state = self.mcp_apps.lock_recover();
        state.specs = specs;
        state.sessions.clear();
    }

    /// Handles one message from an embed's app (`message`, JSON). `theme` is the page's theme
    /// (`"light"` / `"dark"`), `client_version` the SDK version for `hostInfo`.
    pub fn mcp_app_handle_message(
        &self,
        id: &str,
        message: &str,
        theme: &str,
        client_version: &str,
    ) -> BridgeOutcome {
        let mut out = BridgeOutcome::none();
        let mut state = self.mcp_apps.lock_recover();
        let Some(spec) = state.spec(id).cloned() else { return out };
        if message.len() > MCP_APP_MAX_MESSAGE_BYTES {
            return out;
        }
        let parsed: serde_json::Value = match serde_json::from_str(message) {
            Ok(v) => v,
            Err(_) => {
                out.reply = rpc_error(&serde_json::Value::Null, RPC_PARSE_ERROR, "Parse error");
                return out;
            }
        };
        if parsed.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
            return out;
        }
        let Some(method) = parsed.get("method").and_then(|m| m.as_str()) else {
            return out; // A response to a host request.
        };
        let params = parsed.get("params").cloned().unwrap_or(serde_json::Value::Null);
        let session = state.sessions.entry(id.to_string()).or_default();
        let request_id = parsed.get("id").filter(|v| !v.is_null()).cloned();
        let Some(rid) = request_id else {
            // A notification.
            match method {
                "ui/notifications/initialized" if session.initialized && !session.ready => {
                    session.ready = true;
                    session.last_theme = Some(theme.to_string());
                    out.became_ready = true;
                }
                "ui/notifications/size-changed" => {
                    if let Some(h) = params.get("height").and_then(|h| h.as_f64()) {
                        if h.is_finite() && h >= 0.0 {
                            out.height = h.ceil().min(MCP_APP_MAX_HEIGHT);
                        }
                    }
                }
                "ui/notifications/request-teardown" if session.initialized => {
                    out.actions = spec
                        .action("onRequestTeardown")
                        .map(|a| vec![action_with_event(a, &serde_json::json!({}))])
                        .unwrap_or_default();
                }
                _ => {}
            }
            return out;
        };
        if method == "ui/initialize" {
            session.initialized = true;
            out.reply = rpc_result(
                &rid,
                serde_json::json!({
                    "protocolVersion": MCP_APP_PROTOCOL_VERSION,
                    "hostInfo": {"name": "aetherux", "version": client_version},
                    "hostCapabilities": {"openLinks": {}, "serverTools": {}, "logging": {}},
                    "hostContext": host_context(&spec, theme),
                }),
            );
            return out;
        }
        if method == "ping" {
            out.reply = rpc_result(&rid, serde_json::json!({}));
            return out;
        }
        if !session.initialized {
            out.reply = rpc_error(&rid, RPC_INVALID_REQUEST, "Send ui/initialize first.");
            return out;
        }
        let event = if params.is_object() { params.clone() } else { serde_json::json!({}) };
        let run = |trigger: &str, event: &serde_json::Value| -> Vec<layout_proto::Action> {
            spec.action(trigger).map(|a| vec![action_with_event(a, event)]).unwrap_or_default()
        };
        match method {
            "tools/call" => {
                if !event.get("name").is_some_and(|n| n.is_string()) {
                    out.reply =
                        rpc_error(&rid, RPC_INVALID_PARAMS, "tools/call needs {name, arguments}.");
                    return out;
                }
                out.actions = run("onToolCall", &event);
                out.tool_call_id = rid.to_string();
                out.event = event.to_string();
            }
            "ui/message" => {
                out.actions = run("onMessage", &event);
                out.reply = rpc_result(&rid, serde_json::json!({}));
            }
            "ui/update-model-context" => {
                out.actions = run("onContextUpdate", &event);
                out.reply = rpc_result(&rid, serde_json::json!({}));
            }
            "ui/download-file" => {
                out.actions = run("onDownloadFile", &event);
                out.reply = rpc_result(&rid, serde_json::json!({}));
            }
            "ui/open-link" => {
                let url = event.get("url").and_then(|u| u.as_str()).unwrap_or_default();
                let lower = url.trim().to_ascii_lowercase();
                if !(lower.starts_with("https://") || lower.starts_with("http://"))
                    || url.chars().any(|c| c.is_control())
                {
                    out.reply =
                        rpc_error(&rid, RPC_INVALID_PARAMS, "Only http(s) links can be opened.");
                    return out;
                }
                let url_event = serde_json::json!({"url": url.trim()});
                out.actions = run("onOpenLink", &url_event);
                if out.actions.is_empty() {
                    out.open_url = url.trim().to_string();
                }
                out.reply = rpc_result(&rid, serde_json::json!({}));
            }
            "ui/request-display-mode" => {
                out.reply = rpc_result(&rid, serde_json::json!({"mode": "inline"}));
            }
            _ => {
                out.reply =
                    rpc_error(&rid, RPC_METHOD_NOT_FOUND, &format!("Method not found: {method}"));
            }
        }
        out
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherHostState {
    /// Whether the viewport's screen has embeds.
    pub fn mcp_app_has_embeds(&self) -> bool {
        !self.mcp_apps.lock_recover().specs.is_empty()
    }

    /// The screen's embeds (see the module docs for the format).
    pub fn mcp_app_embeds(&self) -> Vec<u8> {
        let state = self.mcp_apps.lock_recover();
        let mut buf = Vec::new();
        write_i32(&mut buf, state.specs.len() as i32);
        for s in state.specs.iter() {
            write_str(&mut buf, s.id.as_bytes());
            write_str(&mut buf, s.server.as_bytes());
            write_str(&mut buf, s.display_mode.as_bytes());
        }
        buf
    }

    /// Negotiated `accept` query token (`"aether"`, `"html"`, or `"aether,html"`) for embed `id`,
    /// or empty when `id` is unknown.
    pub fn mcp_app_accept(&self, id: String) -> String {
        let state = self.mcp_apps.lock_recover();
        state.spec(&id).map(|s| s.accept.to_string()).unwrap_or_default()
    }

    /// Initializes `guest_store` as an isolated child store for native `.pb` embed `id`,
    /// configuring route trust, `connectDomains`, the per-embed Boa realm namespace, the parent
    /// bridge session (`initialized = true, ready = true`), and the initial `mcp.*` state keys.
    #[allow(clippy::too_many_arguments)]
    pub fn mcp_app_init_guest_store(
        &self,
        id: String,
        parent_store: Arc<StateStore>,
        guest_store: Arc<StateStore>,
        guest_namespace: String,
        theme: String,
        trusted: bool,
        connect_domains: Vec<String>,
    ) {
        let mut sanitized_domains = Vec::new();
        for raw in connect_domains {
            let tok = raw.trim();
            if is_safe_connect_domain_token(tok) && !sanitized_domains.iter().any(|d| d == tok) {
                sanitized_domains.push(tok.to_string());
                if sanitized_domains.len() == MAX_CONNECT_DOMAINS {
                    break;
                }
            }
        }
        guest_store.set_route_trusted(trusted);
        // A guest's entities are its own: never the embedding screen's arena.
        guest_store.set_entity_arena_isolated();
        let ns = if guest_namespace.trim().is_empty() {
            format!("mcp_app:{id}:0")
        } else if guest_namespace.starts_with("mcp_app:") {
            guest_namespace
        } else {
            format!("mcp_app:{id}:{guest_namespace}")
        };
        {
            let mut guard = guest_store.mcp_app_guest.lock_recover();
            *guard = Some(McpAppGuestContext {
                embed_id: id.clone(),
                namespace: ns,
                trusted,
                connect_domains: sanitized_domains,
                pending_requests: Vec::new(),
            });
        }
        let spec_opt = {
            let state = self.mcp_apps.lock_recover();
            state.spec(&id).cloned()
        };
        let input_opt = spec_opt
            .as_ref()
            .and_then(|s| evaluate_json(&parent_store, s.input_expr.as_ref(), None));
        let result_opt = spec_opt
            .as_ref()
            .and_then(|s| evaluate_json(&parent_store, s.result_expr.as_ref(), None));
        let ctx_json = match spec_opt.as_ref() {
            Some(s) => host_context(s, &theme),
            None => serde_json::json!({
                "theme": if theme == "dark" { "dark" } else { "light" },
                "displayMode": "inline",
                "availableDisplayModes": ["inline"],
                "styles": {"variables": {}},
            }),
        };
        {
            let mut state = self.mcp_apps.lock_recover();
            let session = state.sessions.entry(id).or_default();
            session.initialized = true;
            session.ready = true;
            session.last_input = input_opt.as_ref().map(ToString::to_string);
            session.last_result = result_opt.as_ref().map(ToString::to_string);
            session.last_theme = Some(theme);
        }
        let host_ctx_val = EvaluatedValue::from_json(&ctx_json);
        let input_val =
            EvaluatedValue::from_json(&input_opt.unwrap_or_else(|| serde_json::json!({})));
        let result_val = match result_opt {
            Some(ref r) => EvaluatedValue::from_json(&tool_result_params(r)),
            None => EvaluatedValue::from_json(&serde_json::json!({})),
        };
        publish_mcp_guest_snapshot(
            &guest_store,
            true,
            false,
            false,
            host_ctx_val,
            input_val,
            result_val,
        );
    }

    /// Synchronizes `mcp.input`, `mcp.result`, and `mcp.hostContext` from `parent_store` / `theme`
    /// onto `guest_store` whenever any value deep-changed since the previous sync. Returns `true`
    /// if any `mcp.*` key changed.
    pub fn mcp_app_sync_guest_store(
        &self,
        id: String,
        parent_store: Arc<StateStore>,
        guest_store: Arc<StateStore>,
        theme: String,
    ) -> bool {
        let (spec, ready) = {
            let state = self.mcp_apps.lock_recover();
            let Some(spec) = state.spec(&id).cloned() else { return false };
            let ready = state.sessions.get(&id).is_some_and(|s| s.ready);
            (spec, ready)
        };
        if !ready {
            return false;
        }
        let input_opt = evaluate_json(&parent_store, spec.input_expr.as_ref(), None);
        let result_opt = evaluate_json(&parent_store, spec.result_expr.as_ref(), None);
        let mut changed_input: Option<serde_json::Value> = None;
        let mut changed_result: Option<serde_json::Value> = None;
        let mut changed_ctx: Option<serde_json::Value> = None;
        {
            let mut state = self.mcp_apps.lock_recover();
            let Some(session) = state.sessions.get_mut(&id).filter(|s| s.ready) else {
                return false;
            };
            if let Some(input) = input_opt {
                let json = input.to_string();
                if session.last_input.as_deref() != Some(json.as_str()) {
                    session.last_input = Some(json);
                    changed_input = Some(input);
                }
            } else if session.last_input.is_some() {
                session.last_input = None;
                changed_input = Some(serde_json::json!({}));
            }
            if let Some(result) = result_opt {
                let json = result.to_string();
                if session.last_result.as_deref() != Some(json.as_str()) {
                    session.last_result = Some(json);
                    changed_result = Some(tool_result_params(&result));
                }
            } else if session.last_result.is_some() {
                session.last_result = None;
                changed_result = Some(serde_json::json!({}));
            }
            if session.last_theme.as_deref() != Some(theme.as_str()) {
                session.last_theme = Some(theme.clone());
                changed_ctx = Some(host_context(&spec, &theme));
            }
        }
        if changed_input.is_none() && changed_result.is_none() && changed_ctx.is_none() {
            return false;
        }
        let host_ctx_val = match changed_ctx {
            Some(ref c) => EvaluatedValue::from_json(c),
            None => guest_store
                .get_evaluated_state("mcp.hostContext")
                .map(|v| (*v).clone())
                .unwrap_or_else(|| EvaluatedValue::from_json(&host_context(&spec, &theme))),
        };
        let input_val = match changed_input {
            Some(ref i) => EvaluatedValue::from_json(i),
            None => guest_store
                .get_evaluated_state("mcp.input")
                .map(|v| (*v).clone())
                .unwrap_or_else(|| EvaluatedValue::Object(HashMap::new())),
        };
        let result_val = match changed_result {
            Some(ref r) => EvaluatedValue::from_json(r),
            None => guest_store
                .get_evaluated_state("mcp.result")
                .map(|v| (*v).clone())
                .unwrap_or_else(|| EvaluatedValue::Object(HashMap::new())),
        };
        publish_mcp_guest_snapshot(
            &guest_store,
            true,
            false,
            false,
            host_ctx_val,
            input_val,
            result_val,
        );
        true
    }

    /// The embed's current `ui://` URI (the literal, or its expression's value); empty when it
    /// has none or the value is not a string.
    pub fn mcp_app_uri(&self, id: String, store: Arc<StateStore>) -> String {
        let id = id.as_str();
        let spec = {
            let state = self.mcp_apps.lock_recover();
            match state.spec(id) {
                Some(s) if !s.resource_uri.is_empty() => return s.resource_uri.clone(),
                Some(s) => s.resource_uri_expr.clone(),
                None => return String::new(),
            }
        };
        let Some(expr) = spec else { return String::new() };
        let mut evaluator = AstEvaluator::new(store);
        match evaluator.evaluate(&expr) {
            Ok(EvaluatedValue::String(s)) => s,
            _ => String::new(),
        }
    }

    /// The embed's actions for `trigger` (the first per trigger), each with `$event` (`event_json`)
    /// bound; see the module docs for the format.
    pub fn mcp_app_actions(&self, id: String, trigger: String, event_json: String) -> Vec<u8> {
        let (id, trigger) = (id.as_str(), trigger.as_str());
        let event: serde_json::Value = serde_json::from_str(&event_json)
            .unwrap_or(serde_json::Value::Object(Default::default()));
        let state = self.mcp_apps.lock_recover();
        let action =
            state.spec(id).and_then(|s| s.action(trigger)).map(|a| action_with_event(a, &event));
        let mut buf = Vec::new();
        write_i32(&mut buf, i32::from(action.is_some()));
        if let Some(a) = action {
            write_action(&mut buf, a.as_view());
        }
        buf
    }

    /// The embed's web view starts a new document: its bridge session starts over. Returns the
    /// `ui/resource-teardown` request to post to the old document first, or empty when it never
    /// finished its handshake.
    pub fn mcp_app_reset_session(&self, id: String) -> String {
        let mut state = self.mcp_apps.lock_recover();
        let Some(session) = state.sessions.remove(&id) else { return String::new() };
        if !session.ready {
            return String::new();
        }
        let request = session.next_request + 1;
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": format!("aether-{request}"),
            "method": "ui/resource-teardown",
            "params": {},
        })
        .to_string()
    }

    /// [`Self::mcp_app_handle_message`] in the cursor format of the module docs.
    pub fn mcp_app_handle_message_encoded(
        &self,
        id: String,
        message: String,
        theme: String,
        client_version: String,
    ) -> Vec<u8> {
        self.mcp_app_handle_message(&id, &message, &theme, &client_version).encode()
    }

    /// The reply to a `tools/call` whose actions ran: the embed's `tool_call_result_expr`
    /// evaluated with `$event` (`event_json`), or `{}`.
    pub fn mcp_app_complete_tool_call(
        &self,
        id: String,
        store: Arc<StateStore>,
        tool_call_id: String,
        event_json: String,
    ) -> String {
        let rid: serde_json::Value =
            serde_json::from_str(&tool_call_id).unwrap_or(serde_json::Value::Null);
        let expr = {
            let state = self.mcp_apps.lock_recover();
            state.spec(&id).and_then(|s| s.tool_call_result_expr.clone())
        };
        let event: serde_json::Value =
            serde_json::from_str(&event_json).unwrap_or(serde_json::json!({}));
        let result =
            evaluate_json(&store, expr.as_ref(), Some(&event)).unwrap_or(serde_json::json!({}));
        rpc_result(&rid, result)
    }

    /// The notifications a ready app has not seen yet: `tool-input` / `tool-result` whose value
    /// changed (deep equality) since they were last sent, and `host-context-changed` when the
    /// theme changed. Call after the handshake and after every state change.
    pub fn mcp_app_pending_notifications(
        &self,
        id: String,
        store: Arc<StateStore>,
        theme: String,
    ) -> Vec<u8> {
        let (id, theme) = (id.as_str(), theme.as_str());
        let (spec, ready) = {
            let state = self.mcp_apps.lock_recover();
            let Some(spec) = state.spec(id).cloned() else { return Vec::new() };
            let ready = state.sessions.get(id).is_some_and(|s| s.ready);
            (spec, ready)
        };
        if !ready {
            return Vec::new();
        }
        let input = evaluate_json(&store, spec.input_expr.as_ref(), None);
        let result = evaluate_json(&store, spec.result_expr.as_ref(), None);
        let mut messages = Vec::new();
        {
            let mut state = self.mcp_apps.lock_recover();
            let Some(session) = state.sessions.get_mut(id).filter(|s| s.ready) else {
                return Vec::new();
            };
            if let Some(input) = input {
                let json = input.to_string();
                if session.last_input.as_deref() != Some(json.as_str()) {
                    session.last_input = Some(json);
                    messages.push(notification(
                        "ui/notifications/tool-input",
                        serde_json::json!({"arguments": input}),
                    ));
                }
            }
            if let Some(result) = result {
                let json = result.to_string();
                if session.last_result.as_deref() != Some(json.as_str()) {
                    session.last_result = Some(json);
                    messages.push(notification(
                        "ui/notifications/tool-result",
                        tool_result_params(&result),
                    ));
                }
            }
            if session.last_theme.as_deref() != Some(theme) {
                session.last_theme = Some(theme.to_string());
                let ctx = host_context(&spec, theme);
                messages.push(notification(
                    "ui/notifications/host-context-changed",
                    serde_json::json!({"theme": ctx["theme"], "styles": ctx["styles"]}),
                ));
            }
        }
        let mut buf = Vec::new();
        write_i32(&mut buf, messages.len() as i32);
        for m in &messages {
            write_str(&mut buf, m.as_bytes());
        }
        buf
    }
}

#[cfg(test)]
#[path = "mcp_apps_tests.rs"]
mod tests;
