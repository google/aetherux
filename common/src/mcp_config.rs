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

//! The MCP servers an app embeds MCP Apps from (`mcp` in
//! `aether_app_config.json`), and which of their embeds the app trusts
//! (`sandbox.trusted_embeds`).
//!
//! ```json
//! "mcp": {
//!   "servers": {
//!     "flights": {
//!       "url": "https://flights.example.com/mcp",
//!       "transport": "streamable_http",
//!       "headers": { "X-Api-Version": "1" },
//!       "auth": { "credential_provider": "flights" },
//!       "uri_prefixes": ["ui://flights/"],
//!       "formats": ["html"]
//!     }
//!   },
//!   "embeds": {
//!     "accepted_formats": ["html"],
//!     "resolver": "server",
//!     "cache_ttl_seconds": 300,
//!     "max_concurrent": 4,
//!     "timeout_ms": 10000
//!   }
//! },
//! "sandbox": {
//!   "trusted_embeds": [ { "server": "flights", "uris": ["ui://flights/*"] } ]
//! }
//! ```
//!
//! Everything is optional: no `mcp` section means no server resolution, and an
//! embed is untrusted unless a `sandbox.trusted_embeds` rule matches its
//! `(server, uri)`. The server (`/_aether/api/v1/mcp_apps/resolve`) and the bundler
//! read the section through [`McpConfig::from_app_config`]; anything malformed
//! is an error naming the key, never a guess.

use std::collections::BTreeMap;

use serde_json::Value;

/// The MIME type of an HTML MCP App resource (SEP-1865).
pub const MCP_APP_HTML_MIME_TYPE: &str = "text/html;profile=mcp-app";
/// The MIME type of a native Aether `.pb` MCP App resource.
pub const MCP_APP_AETHER_PB_MIME_TYPE: &str = "application/x-aether-pb;profile=mcp-app";

/// Default `mcp.embeds.cache_ttl_seconds`.
pub const DEFAULT_CACHE_TTL_SECONDS: u64 = 300;
/// Largest `mcp.embeds.cache_ttl_seconds` (one day).
pub const MAX_CACHE_TTL_SECONDS: u64 = 86_400;
/// Default `mcp.embeds.max_concurrent`.
pub const DEFAULT_MAX_CONCURRENT: usize = 4;
/// Largest `mcp.embeds.max_concurrent`.
pub const MAX_MAX_CONCURRENT: usize = 64;
/// Default `mcp.embeds.timeout_ms`: the deadline of one upstream resolution.
pub const DEFAULT_TIMEOUT_MS: u64 = 10_000;
/// Smallest and largest `mcp.embeds.timeout_ms`.
pub const MIN_TIMEOUT_MS: u64 = 100;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
/// Longest `ui://` URI the resolver accepts.
pub const MAX_UI_URI_LEN: usize = 2048;

/// A format an embed can be served in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum McpAppFormat {
    /// `text/html;profile=mcp-app`, rendered in a sandboxed frame.
    Html,
    /// `application/x-aether-pb;profile=mcp-app` (Phase 3b).
    Aether,
}

impl McpAppFormat {
    /// The config / wire spelling: `"html"` or `"aether"`.
    pub fn as_str(self) -> &'static str {
        match self {
            McpAppFormat::Html => "html",
            McpAppFormat::Aether => "aether",
        }
    }

    /// Parses `"html"` / `"aether"` (exact, lowercase).
    pub fn parse(s: &str) -> Option<McpAppFormat> {
        match s {
            "html" => Some(McpAppFormat::Html),
            "aether" => Some(McpAppFormat::Aether),
            _ => None,
        }
    }
}

/// Who resolves `ui://` resources (`mcp.embeds.resolver`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McpResolverKind {
    /// The Aether server proxies `resources/read` (the default).
    #[default]
    Server,
    /// Always the embedding host's `mcp.readResource`; the server refuses.
    Host,
}

/// One `mcp.servers.<name>` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerConfig {
    /// The key in `mcp.servers`: `[A-Za-z0-9_-]+`.
    pub name: String,
    /// The Streamable HTTP endpoint, `http(s)://host[:port]/path`.
    pub url: String,
    /// Extra request headers, validated (no credentials, cookies or headers the
    /// transport owns).
    pub headers: Vec<(String, String)>,
    /// `auth.credential_provider`: names the credential the server attaches
    /// (`Authorization: Bearer`). The credential itself never lives in the
    /// config.
    pub credential_provider: Option<String>,
    /// `ui://` prefixes routed to this server when an embed names no server.
    pub uri_prefixes: Vec<String>,
    /// What the server can serve; `None` when the config does not say.
    pub formats: Option<Vec<McpAppFormat>>,
}

impl McpServerConfig {
    /// Whether the server may serve `format` (`true` when `formats` is absent).
    pub fn serves(&self, format: McpAppFormat) -> bool {
        self.formats.as_ref().is_none_or(|f| f.contains(&format))
    }
}

/// `mcp.embeds`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpEmbedsConfig {
    /// App-wide preference order; `None` when the config does not restrict it.
    pub accepted_formats: Option<Vec<McpAppFormat>>,
    pub resolver: McpResolverKind,
    /// How long a successful `resources/read` is reused, and the `max-age` of
    /// content-hashed proxy responses. 0 disables both.
    pub cache_ttl_seconds: u64,
    /// Upstream requests in flight at once, across all servers.
    pub max_concurrent: usize,
    /// Deadline of one upstream resolution (initialize + read).
    pub timeout_ms: u64,
}

impl Default for McpEmbedsConfig {
    fn default() -> Self {
        Self {
            accepted_formats: None,
            resolver: McpResolverKind::Server,
            cache_ttl_seconds: DEFAULT_CACHE_TTL_SECONDS,
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

impl McpEmbedsConfig {
    /// Whether the app accepts `format` (`true` when unrestricted).
    pub fn accepts(&self, format: McpAppFormat) -> bool {
        self.accepted_formats.as_ref().is_none_or(|f| f.contains(&format))
    }
}

/// One `sandbox.trusted_embeds` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedEmbedRule {
    /// A server name from `mcp.servers`.
    pub server: String,
    /// `ui://` globs: exact, or a trailing `*` prefix match.
    pub uris: Vec<String>,
}

/// Why a `ui://` URI has no server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpRouteError {
    /// The embed named a server the config does not list.
    UnknownServer(String),
    /// No explicit server, no matching prefix, and not exactly one server.
    NoRoute,
}

impl std::fmt::Display for McpRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            McpRouteError::UnknownServer(name) => {
                write!(f, "unknown MCP server `{name}` (not in `mcp.servers`)")
            }
            McpRouteError::NoRoute => write!(
                f,
                "no MCP server routes this URI (name a server, or add a matching `uri_prefixes` entry)"
            ),
        }
    }
}

/// `mcp` and `sandbox.trusted_embeds`, validated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpConfig {
    pub servers: BTreeMap<String, McpServerConfig>,
    pub embeds: McpEmbedsConfig,
    pub trusted_embeds: Vec<TrustedEmbedRule>,
}

impl McpConfig {
    /// Reads and validates `mcp` and `sandbox.trusted_embeds` from a parsed
    /// `aether_app_config.json`. Missing keys take their defaults; anything
    /// malformed or unknown is an error naming the key.
    pub fn from_app_config(config: &Value) -> Result<McpConfig, String> {
        let mut out = McpConfig::default();
        if let Some(mcp) = config.get("mcp").filter(|v| !v.is_null()) {
            let obj = mcp.as_object().ok_or("`mcp` must be an object")?;
            reject_unknown_keys(obj, "mcp", &["servers", "embeds"])?;
            if let Some(servers) = obj.get("servers").filter(|v| !v.is_null()) {
                let servers = servers
                    .as_object()
                    .ok_or("`mcp.servers` must be an object of named servers")?;
                for (name, entry) in servers {
                    let server = parse_server(name, entry)?;
                    out.servers.insert(name.clone(), server);
                }
            }
            if let Some(embeds) = obj.get("embeds").filter(|v| !v.is_null()) {
                out.embeds = parse_embeds(embeds)?;
            }
            check_prefix_collisions(&out.servers)?;
        }
        if let Some(rules) = config.pointer("/sandbox/trusted_embeds").filter(|v| !v.is_null()) {
            let rules = rules
                .as_array()
                .ok_or("`sandbox.trusted_embeds` must be a list of { server, uris } rules")?;
            for (i, rule) in rules.iter().enumerate() {
                out.trusted_embeds.push(parse_trust_rule(i, rule, &out.servers)?);
            }
        }
        Ok(out)
    }

    /// The server a `ui://` URI resolves against: an explicit `server` wins;
    /// otherwise the longest matching `uri_prefixes` entry; otherwise the only
    /// configured server.
    pub fn route(
        &self,
        explicit_server: Option<&str>,
        uri: &str,
    ) -> Result<&McpServerConfig, McpRouteError> {
        if let Some(name) = explicit_server.filter(|s| !s.is_empty()) {
            return self
                .servers
                .get(name)
                .ok_or_else(|| McpRouteError::UnknownServer(name.to_string()));
        }
        let mut best: Option<(&McpServerConfig, usize)> = None;
        for server in self.servers.values() {
            for prefix in &server.uri_prefixes {
                if uri.starts_with(prefix.as_str())
                    && best.is_none_or(|(_, len)| prefix.len() > len)
                {
                    best = Some((server, prefix.len()));
                }
            }
        }
        if let Some((server, _)) = best {
            return Ok(server);
        }
        if self.servers.len() == 1 {
            if let Some(server) = self.servers.values().next() {
                return Ok(server);
            }
        }
        Err(McpRouteError::NoRoute)
    }

    /// Whether a `sandbox.trusted_embeds` rule matches `(server, uri)`.
    /// Embeds are untrusted otherwise, and an invalid URI is never trusted.
    pub fn is_embed_trusted(&self, server: &str, uri: &str) -> bool {
        if validate_ui_uri(uri).is_err() {
            return false;
        }
        self.trusted_embeds
            .iter()
            .filter(|rule| rule.server == server)
            .any(|rule| rule.uris.iter().any(|glob| ui_uri_glob_matches(glob, uri)))
    }
}

/// Whether `uri` matches a `trusted_embeds` glob: exactly, or by prefix when
/// the glob ends in `*` (the `trusted_routes` syntax).
pub fn ui_uri_glob_matches(glob: &str, uri: &str) -> bool {
    match glob.strip_suffix('*') {
        Some(prefix) => uri.starts_with(prefix),
        None => uri == glob,
    }
}

/// Checks that `uri` is a `ui://` resource URI the resolver will pass on:
/// `ui://` followed by printable, non-space ASCII, without a backslash or a
/// `.` / `..` path segment, at most [`MAX_UI_URI_LEN`] bytes.
pub fn validate_ui_uri(uri: &str) -> Result<(), String> {
    let Some(rest) = uri.strip_prefix("ui://") else {
        return Err("the resource URI must start with `ui://`".to_string());
    };
    if rest.is_empty() {
        return Err("the resource URI names no resource".to_string());
    }
    if uri.len() > MAX_UI_URI_LEN {
        return Err(format!("the resource URI is longer than {MAX_UI_URI_LEN} bytes"));
    }
    if !uri.bytes().all(|b| b.is_ascii_graphic()) || uri.contains('\\') {
        return Err("the resource URI may only hold printable ASCII without spaces or backslashes"
            .to_string());
    }
    let path = rest.split(['?', '#']).next().unwrap_or("");
    if path.split('/').any(|seg| seg == "." || seg == "..") {
        return Err("the resource URI may not hold `.` or `..` segments".to_string());
    }
    Ok(())
}

/// `[A-Za-z0-9_-]+`: server and credential provider names.
fn is_simple_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn reject_unknown_keys(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    known: &[&str],
) -> Result<(), String> {
    for key in obj.keys() {
        if !known.contains(&key.as_str()) {
            return Err(format!(
                "`{path}` has unknown key `{key}` (expected one of: {})",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

fn parse_string_list(value: &Value, path: &str) -> Result<Vec<String>, String> {
    let items = value.as_array().ok_or_else(|| format!("`{path}` must be a list of strings"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("`{path}` entries must be strings, not {item}"))
        })
        .collect()
}

fn parse_formats(value: &Value, path: &str) -> Result<Vec<McpAppFormat>, String> {
    let mut out = Vec::new();
    for item in parse_string_list(value, path)? {
        let format = McpAppFormat::parse(&item).ok_or_else(|| {
            format!("`{path}` entries must be \"html\" or \"aether\", not \"{item}\"")
        })?;
        if out.contains(&format) {
            return Err(format!("`{path}` lists \"{item}\" twice"));
        }
        out.push(format);
    }
    if out.is_empty() {
        return Err(format!("`{path}` must list at least one format"));
    }
    Ok(out)
}

fn parse_u64_in(value: &Value, path: &str, min: u64, max: u64) -> Result<u64, String> {
    value
        .as_u64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("`{path}` must be an integer from {min} to {max}, not {value}"))
}

/// Validates an MCP endpoint URL: `http://` or `https://`, a host, no
/// credentials, fragment or whitespace.
fn validate_server_url(url: &str, path: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| format!("`{path}` must be an http:// or https:// URL, not \"{url}\""))?;
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!("`{path}` may not contain spaces or control characters"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("`{path}` names no host"));
    }
    if authority.contains('@') {
        return Err(format!(
            "`{path}` may not embed credentials; use `auth.credential_provider` instead"
        ));
    }
    if url.contains('#') {
        return Err(format!("`{path}` may not have a fragment"));
    }
    Ok(())
}

/// Headers a config may not set: credentials and cookies (secrets never live in
/// the config, and the app user's cookies are never forwarded), and headers
/// the transport owns.
const RESERVED_HEADERS: &[&str] = &[
    "accept",
    "authorization",
    "connection",
    "content-length",
    "content-type",
    "cookie",
    "host",
    "keep-alive",
    "last-event-id",
    "mcp-protocol-version",
    "mcp-session-id",
    "origin",
    "proxy-authorization",
    "proxy-connection",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn is_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn parse_headers(value: &Value, path: &str) -> Result<Vec<(String, String)>, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| format!("`{path}` must be an object of header names to values"))?;
    let mut out = Vec::new();
    for (name, val) in obj {
        if !is_header_name(name) {
            return Err(format!("`{path}` has an invalid header name \"{name}\""));
        }
        let lower = name.to_ascii_lowercase();
        if RESERVED_HEADERS.contains(&lower.as_str()) || lower.starts_with("proxy-") {
            return Err(format!(
                "`{path}.{name}` may not be set here (credentials go through \
                 `auth.credential_provider`; the transport owns the rest)"
            ));
        }
        let val =
            val.as_str().ok_or_else(|| format!("`{path}.{name}` must be a string, not {val}"))?;
        if !val.bytes().all(|b| b == b'\t' || (0x20..0x7f).contains(&b)) {
            return Err(format!("`{path}.{name}` may only hold printable ASCII"));
        }
        out.push((name.clone(), val.trim().to_string()));
    }
    Ok(out)
}

fn parse_server(name: &str, entry: &Value) -> Result<McpServerConfig, String> {
    let path = format!("mcp.servers.{name}");
    if !is_simple_name(name) {
        return Err(format!(
            "`mcp.servers` key \"{name}\" must be 1-64 characters of [A-Za-z0-9_-]"
        ));
    }
    let obj = entry.as_object().ok_or_else(|| format!("`{path}` must be an object"))?;
    reject_unknown_keys(
        obj,
        &path,
        &["url", "transport", "headers", "auth", "uri_prefixes", "formats"],
    )?;
    let url = obj
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| format!("`{path}.url` is required and must be a string"))?;
    validate_server_url(url, &format!("{path}.url"))?;
    match obj.get("transport") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s == "streamable_http" => {}
        Some(other) => {
            return Err(format!("`{path}.transport` must be \"streamable_http\", not {other}"))
        }
    }
    let headers = match obj.get("headers").filter(|v| !v.is_null()) {
        Some(h) => parse_headers(h, &format!("{path}.headers"))?,
        None => Vec::new(),
    };
    let credential_provider = match obj.get("auth").filter(|v| !v.is_null()) {
        Some(auth) => {
            let auth_path = format!("{path}.auth");
            let auth_obj =
                auth.as_object().ok_or_else(|| format!("`{auth_path}` must be an object"))?;
            reject_unknown_keys(auth_obj, &auth_path, &["credential_provider"])?;
            match auth_obj.get("credential_provider") {
                None | Some(Value::Null) => None,
                Some(Value::String(p)) if is_simple_name(p) => Some(p.clone()),
                Some(other) => {
                    return Err(format!(
                        "`{auth_path}.credential_provider` must be a name of [A-Za-z0-9_-], not {other}"
                    ))
                }
            }
        }
        None => None,
    };
    let mut uri_prefixes = Vec::new();
    if let Some(prefixes) = obj.get("uri_prefixes").filter(|v| !v.is_null()) {
        let prefixes_path = format!("{path}.uri_prefixes");
        for prefix in parse_string_list(prefixes, &prefixes_path)? {
            if !prefix.starts_with("ui://")
                || prefix.len() > MAX_UI_URI_LEN
                || !prefix.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(format!(
                    "`{prefixes_path}` entries must be `ui://` prefixes, not \"{prefix}\""
                ));
            }
            if !uri_prefixes.contains(&prefix) {
                uri_prefixes.push(prefix);
            }
        }
    }
    let formats = match obj.get("formats").filter(|v| !v.is_null()) {
        Some(f) => Some(parse_formats(f, &format!("{path}.formats"))?),
        None => None,
    };
    Ok(McpServerConfig {
        name: name.to_string(),
        url: url.to_string(),
        headers,
        credential_provider,
        uri_prefixes,
        formats,
    })
}

fn parse_embeds(value: &Value) -> Result<McpEmbedsConfig, String> {
    let obj = value.as_object().ok_or("`mcp.embeds` must be an object")?;
    reject_unknown_keys(
        obj,
        "mcp.embeds",
        &["accepted_formats", "resolver", "cache_ttl_seconds", "max_concurrent", "timeout_ms"],
    )?;
    let mut out = McpEmbedsConfig::default();
    if let Some(f) = obj.get("accepted_formats").filter(|v| !v.is_null()) {
        out.accepted_formats = Some(parse_formats(f, "mcp.embeds.accepted_formats")?);
    }
    out.resolver = match obj.get("resolver") {
        None | Some(Value::Null) => McpResolverKind::Server,
        Some(Value::String(s)) if s == "server" => McpResolverKind::Server,
        Some(Value::String(s)) if s == "host" => McpResolverKind::Host,
        Some(other) => {
            return Err(format!(
                "`mcp.embeds.resolver` must be \"server\" or \"host\", not {other}"
            ))
        }
    };
    if let Some(v) = obj.get("cache_ttl_seconds").filter(|v| !v.is_null()) {
        out.cache_ttl_seconds =
            parse_u64_in(v, "mcp.embeds.cache_ttl_seconds", 0, MAX_CACHE_TTL_SECONDS)?;
    }
    if let Some(v) = obj.get("max_concurrent").filter(|v| !v.is_null()) {
        out.max_concurrent =
            parse_u64_in(v, "mcp.embeds.max_concurrent", 1, MAX_MAX_CONCURRENT as u64)? as usize;
    }
    if let Some(v) = obj.get("timeout_ms").filter(|v| !v.is_null()) {
        out.timeout_ms = parse_u64_in(v, "mcp.embeds.timeout_ms", MIN_TIMEOUT_MS, MAX_TIMEOUT_MS)?;
    }
    Ok(out)
}

/// Two servers claiming the same prefix would make routing depend on map order.
fn check_prefix_collisions(servers: &BTreeMap<String, McpServerConfig>) -> Result<(), String> {
    let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
    for server in servers.values() {
        for prefix in &server.uri_prefixes {
            if let Some(other) = owners.insert(prefix.as_str(), server.name.as_str()) {
                return Err(format!(
                    "`uri_prefixes` entry \"{prefix}\" is claimed by both `mcp.servers.{other}` \
                     and `mcp.servers.{}`",
                    server.name
                ));
            }
        }
    }
    Ok(())
}

fn parse_trust_rule(
    index: usize,
    rule: &Value,
    servers: &BTreeMap<String, McpServerConfig>,
) -> Result<TrustedEmbedRule, String> {
    let path = format!("sandbox.trusted_embeds[{index}]");
    let obj = rule.as_object().ok_or_else(|| format!("`{path}` must be an object"))?;
    reject_unknown_keys(obj, &path, &["server", "uris"])?;
    let server = obj
        .get("server")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{path}.server` is required and must be a string"))?;
    if !servers.contains_key(server) {
        return Err(format!("`{path}.server` names \"{server}\", which is not in `mcp.servers`"));
    }
    let uris_value =
        obj.get("uris").ok_or_else(|| format!("`{path}.uris` is required (a list of globs)"))?;
    let uris = parse_string_list(uris_value, &format!("{path}.uris"))?;
    if uris.is_empty() {
        return Err(format!("`{path}.uris` must list at least one `ui://` glob"));
    }
    for glob in &uris {
        let literal = glob.strip_suffix('*').unwrap_or(glob);
        if !literal.starts_with("ui://")
            || literal.contains('*')
            || !glob.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(format!(
                "`{path}.uris` entries must be `ui://` URIs, optionally ending in `*`, not \"{glob}\""
            ));
        }
    }
    Ok(TrustedEmbedRule { server: server.to_string(), uris })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "mcp": {
                "servers": {
                    "flights": {
                        "url": "https://flights.example.com/mcp",
                        "transport": "streamable_http",
                        "headers": { "X-Api-Version": "1" },
                        "auth": { "credential_provider": "flights" },
                        "uri_prefixes": ["ui://flights/"],
                        "formats": ["html"]
                    },
                    "hotels": {
                        "url": "http://127.0.0.1:9000/mcp",
                        "uri_prefixes": ["ui://flights/hotels/", "ui://hotels/"]
                    }
                },
                "embeds": {
                    "accepted_formats": ["html"],
                    "resolver": "server",
                    "cache_ttl_seconds": 60,
                    "max_concurrent": 2,
                    "timeout_ms": 500
                }
            },
            "sandbox": {
                "trusted_routes": ["index.tsx"],
                "trusted_embeds": [ { "server": "flights", "uris": ["ui://flights/*"] } ]
            }
        })
    }

    #[test]
    fn absent_sections_are_empty_and_closed() {
        let cfg = McpConfig::from_app_config(&json!({})).unwrap();
        assert_eq!(cfg, McpConfig::default());
        assert!(cfg.servers.is_empty());
        assert_eq!(cfg.route(None, "ui://x/y"), Err(McpRouteError::NoRoute));
        assert!(!cfg.is_embed_trusted("flights", "ui://flights/a"));
        assert_eq!(cfg.embeds.cache_ttl_seconds, DEFAULT_CACHE_TTL_SECONDS);
        assert_eq!(cfg.embeds.max_concurrent, DEFAULT_MAX_CONCURRENT);
        assert_eq!(McpConfig::from_app_config(&Value::Null).unwrap(), McpConfig::default());
    }

    #[test]
    fn parses_the_full_section() {
        let cfg = McpConfig::from_app_config(&sample()).unwrap();
        let flights = &cfg.servers["flights"];
        assert_eq!(flights.url, "https://flights.example.com/mcp");
        assert_eq!(flights.headers, vec![("X-Api-Version".to_string(), "1".to_string())]);
        assert_eq!(flights.credential_provider.as_deref(), Some("flights"));
        assert_eq!(flights.formats, Some(vec![McpAppFormat::Html]));
        assert!(flights.serves(McpAppFormat::Html));
        assert!(!flights.serves(McpAppFormat::Aether));
        let hotels = &cfg.servers["hotels"];
        assert_eq!(hotels.formats, None);
        assert!(hotels.serves(McpAppFormat::Aether));
        assert_eq!(cfg.embeds.accepted_formats, Some(vec![McpAppFormat::Html]));
        assert_eq!(cfg.embeds.cache_ttl_seconds, 60);
        assert_eq!(cfg.embeds.max_concurrent, 2);
        assert_eq!(cfg.embeds.timeout_ms, 500);
        assert_eq!(cfg.trusted_embeds.len(), 1);
    }

    #[test]
    fn routing_prefers_explicit_then_longest_prefix_then_single_server() {
        let cfg = McpConfig::from_app_config(&sample()).unwrap();
        assert_eq!(cfg.route(Some("hotels"), "ui://flights/a").unwrap().name, "hotels");
        assert_eq!(
            cfg.route(Some("cars"), "ui://flights/a"),
            Err(McpRouteError::UnknownServer("cars".to_string()))
        );
        assert_eq!(cfg.route(None, "ui://flights/a").unwrap().name, "flights");
        // `ui://flights/hotels/` is longer than `ui://flights/`.
        assert_eq!(cfg.route(None, "ui://flights/hotels/x").unwrap().name, "hotels");
        assert_eq!(cfg.route(Some(""), "ui://hotels/x").unwrap().name, "hotels");
        assert_eq!(cfg.route(None, "ui://cars/x"), Err(McpRouteError::NoRoute));

        let single = McpConfig::from_app_config(&json!({
            "mcp": { "servers": { "only": { "url": "https://only.example/mcp" } } }
        }))
        .unwrap();
        assert_eq!(single.route(None, "ui://anything/x").unwrap().name, "only");
    }

    #[test]
    fn trust_needs_a_matching_rule() {
        let cfg = McpConfig::from_app_config(&sample()).unwrap();
        assert!(cfg.is_embed_trusted("flights", "ui://flights/search"));
        assert!(cfg.is_embed_trusted("flights", "ui://flights/a/b?c=d"));
        assert!(!cfg.is_embed_trusted("hotels", "ui://flights/search"));
        assert!(!cfg.is_embed_trusted("flights", "ui://flightsx/search"));
        assert!(!cfg.is_embed_trusted("flights", "ui://hotels/search"));
        // Dot segments and invalid URIs are never trusted.
        assert!(!cfg.is_embed_trusted("flights", "ui://flights/../hotels/x"));
        assert!(!cfg.is_embed_trusted("flights", "ui://flights/a b"));

        let exact = McpConfig::from_app_config(&json!({
            "mcp": { "servers": { "s": { "url": "https://s.example/mcp" } } },
            "sandbox": { "trusted_embeds": [ { "server": "s", "uris": ["ui://s/one"] } ] }
        }))
        .unwrap();
        assert!(exact.is_embed_trusted("s", "ui://s/one"));
        assert!(!exact.is_embed_trusted("s", "ui://s/one/two"));
    }

    #[test]
    fn ui_uri_validation() {
        assert!(validate_ui_uri("ui://flights/search").is_ok());
        assert!(validate_ui_uri("ui://flights/a.b/c..d?x=../y").is_ok());
        for bad in [
            "",
            "https://x",
            "ui://",
            "UI://x",
            "ui://a b",
            "ui://a\nb",
            "ui://a\\b",
            "ui://a/../b",
            "ui://a/./b",
            "ui://a/..",
        ] {
            assert!(validate_ui_uri(bad).is_err(), "{bad:?}");
        }
        assert!(validate_ui_uri(&format!("ui://{}", "a".repeat(MAX_UI_URI_LEN))).is_err());
    }

    #[test]
    fn malformed_values_name_the_key() {
        let server = |extra: Value| {
            let mut s = json!({ "url": "https://x.example/mcp" });
            for (k, v) in extra.as_object().unwrap() {
                s[k] = v.clone();
            }
            json!({ "mcp": { "servers": { "s": s } } })
        };
        for (config, key) in [
            (json!({ "mcp": [] }), "`mcp`"),
            (json!({ "mcp": { "server": {} } }), "unknown key `server`"),
            (json!({ "mcp": { "servers": [] } }), "mcp.servers"),
            (json!({ "mcp": { "servers": { "bad name": { "url": "https://x" } } } }), "bad name"),
            (json!({ "mcp": { "servers": { "s": "https://x" } } }), "mcp.servers.s"),
            (json!({ "mcp": { "servers": { "s": {} } } }), "mcp.servers.s.url"),
            (server(json!({ "url": "ftp://x/mcp" })), "mcp.servers.s.url"),
            (server(json!({ "url": "https:///mcp" })), "mcp.servers.s.url"),
            (server(json!({ "url": "https://u:p@x/mcp" })), "credential"),
            (server(json!({ "url": "https://x/m cp" })), "mcp.servers.s.url"),
            (server(json!({ "transport": "stdio" })), "transport"),
            (server(json!({ "headers": ["a"] })), "headers"),
            (server(json!({ "headers": { "Cookie": "a=b" } })), "Cookie"),
            (server(json!({ "headers": { "Authorization": "Bearer x" } })), "Authorization"),
            (server(json!({ "headers": { "Mcp-Session-Id": "x" } })), "Mcp-Session-Id"),
            (server(json!({ "headers": { "Proxy-Foo": "x" } })), "Proxy-Foo"),
            (server(json!({ "headers": { "X-A\r\nB": "x" } })), "invalid header name"),
            (server(json!({ "headers": { "X-A": "a\r\nInjected: 1" } })), "X-A"),
            (server(json!({ "headers": { "X-A": 1 } })), "X-A"),
            (server(json!({ "auth": "token" })), "auth"),
            (server(json!({ "auth": { "token": "x" } })), "unknown key `token`"),
            (server(json!({ "auth": { "credential_provider": "a b" } })), "credential_provider"),
            (server(json!({ "uri_prefixes": "ui://x/" })), "uri_prefixes"),
            (server(json!({ "uri_prefixes": ["https://x/"] })), "uri_prefixes"),
            (server(json!({ "formats": ["pdf"] })), "formats"),
            (server(json!({ "formats": [] })), "formats"),
            (server(json!({ "formats": ["html", "html"] })), "twice"),
            (server(json!({ "secret": "x" })), "unknown key `secret`"),
            (json!({ "mcp": { "embeds": [] } }), "mcp.embeds"),
            (json!({ "mcp": { "embeds": { "resolver": "client" } } }), "resolver"),
            (json!({ "mcp": { "embeds": { "cache_ttl_seconds": -1 } } }), "cache_ttl_seconds"),
            (json!({ "mcp": { "embeds": { "cache_ttl_seconds": 1e9 } } }), "cache_ttl_seconds"),
            (json!({ "mcp": { "embeds": { "max_concurrent": 0 } } }), "max_concurrent"),
            (json!({ "mcp": { "embeds": { "max_concurrent": "4" } } }), "max_concurrent"),
            (json!({ "mcp": { "embeds": { "timeout_ms": 1 } } }), "timeout_ms"),
            (json!({ "mcp": { "embeds": { "accepted_formats": ["svg"] } } }), "accepted_formats"),
            (json!({ "mcp": { "embeds": { "ttl": 1 } } }), "unknown key `ttl`"),
            (json!({ "sandbox": { "trusted_embeds": {} } }), "sandbox.trusted_embeds"),
            (
                json!({ "sandbox": { "trusted_embeds": [ { "server": "s", "uris": ["ui://s/*"] } ] } }),
                "not in `mcp.servers`",
            ),
        ] {
            let err = McpConfig::from_app_config(&config).unwrap_err();
            assert!(err.contains(key), "{config}: {err}");
        }
    }

    #[test]
    fn malformed_trust_rules_name_the_key() {
        let with_rule = |rule: Value| {
            json!({
                "mcp": { "servers": { "s": { "url": "https://s.example/mcp" } } },
                "sandbox": { "trusted_embeds": [rule] }
            })
        };
        for (rule, key) in [
            (json!("s"), "trusted_embeds[0]"),
            (json!({ "uris": ["ui://s/*"] }), "server"),
            (json!({ "server": "s" }), "uris"),
            (json!({ "server": "s", "uris": [] }), "uris"),
            (json!({ "server": "s", "uris": "ui://s/*" }), "uris"),
            (json!({ "server": "s", "uris": ["https://s/*"] }), "uris"),
            (json!({ "server": "s", "uris": ["ui://*/x"] }), "uris"),
            (json!({ "server": "s", "uris": ["*"] }), "uris"),
            (json!({ "server": "s", "uris": ["ui://s/*"], "trust": true }), "unknown key"),
        ] {
            let err = McpConfig::from_app_config(&with_rule(rule.clone())).unwrap_err();
            assert!(err.contains(key), "{rule}: {err}");
        }
    }

    #[test]
    fn duplicate_prefixes_across_servers_are_rejected() {
        let err = McpConfig::from_app_config(&json!({
            "mcp": { "servers": {
                "a": { "url": "https://a.example/mcp", "uri_prefixes": ["ui://x/"] },
                "b": { "url": "https://b.example/mcp", "uri_prefixes": ["ui://x/"] }
            } }
        }))
        .unwrap_err();
        assert!(err.contains("ui://x/") && err.contains("mcp.servers.a"), "{err}");
    }

    #[test]
    fn host_resolver_and_formats() {
        let cfg = McpConfig::from_app_config(&json!({
            "mcp": { "embeds": { "resolver": "host", "accepted_formats": ["aether", "html"] } }
        }))
        .unwrap();
        assert_eq!(cfg.embeds.resolver, McpResolverKind::Host);
        assert!(cfg.embeds.accepts(McpAppFormat::Html));
        assert!(McpEmbedsConfig::default().accepts(McpAppFormat::Aether));
        assert_eq!(McpAppFormat::parse("html").map(McpAppFormat::as_str), Some("html"));
        assert_eq!(McpAppFormat::parse("HTML"), None);
    }
}
