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

//! Server-side resolution of `<McpApp>` embeds (`ui://` MCP App resources).
//!
//! - `GET /_aether/api/v1/mcp_apps/resolve?uri=<ui://…>[&server=<name>][&accept=aether,html]`
//!   routes the URI to the app's local `dist/_aether/mcp_apps/manifest.json` bundle or an
//!   `mcp.servers` entry, negotiates `"aether"` (`application/x-aether-pb;profile=mcp-app`) or
//!   `"html"` (`text/html;profile=mcp-app`), decides trust from `sandbox.trusted_routes` (for
//!   same-app local bundles) or `sandbox.trusted_embeds` (for external servers), and answers
//!   `{format, url, meta, trusted}` with a content-hashed proxy URL.
//! - `GET /_aether/api/v1/mcp_apps/resource?server=<s>&uri=<…>&v=<hash>[&format=html|aether]`
//!   serves either the raw `.pb` screen (`application/x-aether-pb;profile=mcp-app`) or the
//!   self-contained HTML document (`text/html;profile=mcp-app`, transcoding `.pb`-only upstream
//!   resources on the fly when HTML was negotiated) under its `Content-Security-Policy`.
//!
//! Successful upstream reads are cached per `(server, uri)` for
//! `mcp.embeds.cache_ttl_seconds`, concurrent reads of one key share one
//! upstream request, and at most `mcp.embeds.max_concurrent` upstream reads
//! run at once.

pub mod client;
pub mod meta;
#[cfg(test)]
mod tests;
pub mod transcode;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aether_common::mcp_config::{
    validate_ui_uri, McpAppFormat, McpConfig, McpResolverKind, McpRouteError, McpServerConfig,
    MCP_APP_AETHER_PB_MIME_TYPE, MCP_APP_HTML_MIME_TYPE,
};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use self::client::{McpClientError, McpTarget};
use self::meta::UiMeta;

/// Path of the resolve endpoint.
pub const RESOLVE_PATH: &str = "/_aether/api/v1/mcp_apps/resolve";
/// Path of the proxy endpoint.
pub const CONTENT_PATH: &str = "/_aether/api/v1/mcp_apps/resource";
/// Synthetic server identifier for same-app local `dist/_aether/mcp_apps/` bundles.
pub const LOCAL_BUNDLE_SERVER: &str = "_local";
/// `_meta` key carrying companion `.pb` variants on HTML MCP App resources.
pub const AETHER_VARIANTS_META_KEY: &str = "com.google.aetherux/variants";
/// Trust header on proxied documents (`trusted` | `untrusted`).
pub const TRUST_HEADER: &str = "x-aether-trust";
/// Largest resource document served.
pub const MAX_RESOURCE_BYTES: usize = 8 * 1024 * 1024;
/// Most cached resources kept.
const MAX_CACHE_ENTRIES: usize = 256;
/// Prefix of the environment variable holding a credential provider's token.
pub const CREDENTIAL_ENV_PREFIX: &str = "AETHER_MCP_CREDENTIAL_";

/// Characters left unescaped in proxy URL query values (RFC 3986 unreserved).
const QUERY_VALUE: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// Where the server gets the credential an `mcp.servers.<s>.auth`
/// `credential_provider` names. The credential never lives in the config.
pub trait McpCredentialSource: Send + Sync {
    /// The bearer token for `provider`, if one is available.
    fn bearer_token(&self, provider: &str) -> Option<String>;
}

/// Reads `AETHER_MCP_CREDENTIAL_<PROVIDER>` (upper-cased, `-` as `_`).
pub struct EnvCredentialSource;

impl McpCredentialSource for EnvCredentialSource {
    fn bearer_token(&self, provider: &str) -> Option<String> {
        std::env::var(credential_env_var(provider))
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    }
}

/// The environment variable [`EnvCredentialSource`] reads for `provider`.
pub fn credential_env_var(provider: &str) -> String {
    format!("{CREDENTIAL_ENV_PREFIX}{}", provider.to_ascii_uppercase().replace('-', "_"))
}

/// A failed resolution: HTTP status, contract error kind and message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAppError {
    pub status: StatusCode,
    /// `"resolve"`, `"format"` or `"policy"`.
    pub kind: &'static str,
    pub message: String,
}

impl McpAppError {
    pub(crate) fn new(status: StatusCode, kind: &'static str, message: impl Into<String>) -> Self {
        Self { status, kind, message: message.into() }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "resolve", message)
    }

    fn from_client(err: McpClientError) -> Self {
        match err {
            McpClientError::Timeout(m) => Self::new(StatusCode::GATEWAY_TIMEOUT, "resolve", m),
            McpClientError::NotFound(m) => Self::new(StatusCode::NOT_FOUND, "resolve", m),
            McpClientError::Upstream(m) => Self::new(StatusCode::BAD_GATEWAY, "resolve", m),
        }
    }
}

impl IntoResponse for McpAppError {
    fn into_response(self) -> Response {
        let body = json!({ "error": self.message, "kind": self.kind }).to_string();
        (
            self.status,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            body,
        )
            .into_response()
    }
}

/// A resource read and sanitized (HTML, native `.pb`, or both).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAppResource {
    pub html: Option<Vec<u8>>,
    pub pb: Option<Vec<u8>>,
    pub meta: UiMeta,
    /// SHA-256 (hex) of the resource payload(s) and the sanitized metadata.
    pub content_hash: String,
}

/// The successful resolve answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedEmbed {
    pub server: String,
    pub uri: String,
    pub format: McpAppFormat,
    pub trusted: bool,
    pub resource: Arc<McpAppResource>,
}

impl ResolvedEmbed {
    /// The `v` that names this exact response (content, format, metadata and trust).
    pub fn version(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.resource.content_hash.as_bytes());
        h.update(b":");
        h.update(self.format.as_str().as_bytes());
        h.update(if self.trusted { b":trusted".as_slice() } else { b":untrusted".as_slice() });
        hex(&h.finalize())[..16].to_string()
    }

    /// The content-hashed proxy URL.
    pub fn proxy_url(&self) -> String {
        let mut url = format!(
            "{CONTENT_PATH}?server={}&uri={}&v={}",
            utf8_percent_encode(&self.server, QUERY_VALUE),
            utf8_percent_encode(&self.uri, QUERY_VALUE),
            self.version()
        );
        if self.format == McpAppFormat::Aether {
            url.push_str("&format=aether");
        }
        url
    }

    /// The resolve endpoint's JSON body (contract C2).
    pub fn to_json(&self) -> Value {
        json!({
            "format": self.format.as_str(),
            "url": self.proxy_url(),
            "meta": self.resource.meta.to_json(),
            "trusted": self.trusted,
        })
    }
}

/// The query of either endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpAppQuery {
    pub uri: String,
    pub server: Option<String>,
    /// `accept` values, in order (`accept=aether,html` or repeated).
    pub accept: Vec<String>,
    pub version: Option<String>,
    /// Explicit format on the proxy endpoint (`format=html` | `format=aether`).
    pub format: Option<McpAppFormat>,
}

impl McpAppQuery {
    /// Reads the decoded query pairs. `uri`, `server`, `v` and `format` may appear once.
    pub fn from_pairs(pairs: &[(String, String)]) -> Result<McpAppQuery, McpAppError> {
        let mut q = McpAppQuery::default();
        let mut uri = None;
        let mut format_raw = None;
        for (key, value) in pairs {
            let slot = match key.as_str() {
                "uri" => &mut uri,
                "server" => &mut q.server,
                "v" => &mut q.version,
                "format" => &mut format_raw,
                "accept" => {
                    q.accept.extend(
                        value
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                    );
                    continue;
                }
                _ => continue,
            };
            if slot.replace(value.clone()).is_some() {
                return Err(McpAppError::bad_request(format!("`{key}` may appear only once")));
            }
        }
        q.uri = uri.ok_or_else(|| McpAppError::bad_request("missing `uri`"))?;
        validate_ui_uri(&q.uri).map_err(McpAppError::bad_request)?;
        if q.server.as_deref() == Some("") {
            q.server = None;
        }
        if let Some(raw) = format_raw {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let parsed = McpAppFormat::parse(trimmed).ok_or_else(|| {
                    McpAppError::bad_request(format!(
                        "unsupported `format` `{trimmed}`: expected \"html\" or \"aether\""
                    ))
                })?;
                q.format = Some(parsed);
            }
        }
        Ok(q)
    }
}

#[derive(Clone)]
struct CacheEntry {
    at: Instant,
    resource: Arc<McpAppResource>,
}

type CacheKey = (String, String);

/// The resolver: routing, trust, cache and upstream concurrency.
pub struct McpAppService {
    credentials: Arc<dyn McpCredentialSource>,
    cache: Mutex<HashMap<CacheKey, CacheEntry>>,
    inflight: Mutex<HashMap<CacheKey, Arc<tokio::sync::Mutex<()>>>>,
    limiter: Mutex<(usize, Arc<Semaphore>)>,
    parsed: Mutex<Option<(Arc<crate::config::AppConfig>, Arc<Result<McpConfig, String>>)>>,
}

struct InflightCleanup<'a> {
    service: &'a McpAppService,
    key: &'a CacheKey,
    gate: &'a Arc<tokio::sync::Mutex<()>>,
}

impl Drop for InflightCleanup<'_> {
    fn drop(&mut self) {
        let mut inflight = self.service.inflight.lock().unwrap_or_else(|e| e.into_inner());
        // The map and this waiter hold the only references: nobody else waits.
        if inflight
            .get(self.key)
            .is_some_and(|g| Arc::ptr_eq(g, self.gate) && Arc::strong_count(g) <= 2)
        {
            inflight.remove(self.key);
        }
    }
}

/// The process-wide service the endpoints use.
pub fn service() -> &'static McpAppService {
    static SERVICE: std::sync::OnceLock<McpAppService> = std::sync::OnceLock::new();
    SERVICE.get_or_init(|| McpAppService::new(Arc::new(EnvCredentialSource)))
}

impl McpAppService {
    pub fn new(credentials: Arc<dyn McpCredentialSource>) -> Self {
        Self {
            credentials,
            cache: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
            limiter: Mutex::new((0, Arc::new(Semaphore::new(0)))),
            parsed: Mutex::new(None),
        }
    }

    /// The validated `mcp` config of `app` (parsed once per loaded config).
    pub fn config_for(
        &self,
        app: &Arc<crate::config::AppConfig>,
    ) -> Arc<Result<McpConfig, String>> {
        let mut parsed = self.parsed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cfg, result)) = parsed.as_ref() {
            if Arc::ptr_eq(cfg, app) {
                return result.clone();
            }
        }
        let result = Arc::new(app.mcp_config());
        *parsed = Some((app.clone(), result.clone()));
        result
    }

    /// Resolves an embed against `cfg` without local app bundle lookup.
    pub async fn resolve(
        &self,
        cfg: &McpConfig,
        q: &McpAppQuery,
    ) -> Result<ResolvedEmbed, McpAppError> {
        self.resolve_with_app(cfg, None, q).await
    }

    /// Resolves an embed: checks same-app local `dist/_aether/mcp_apps/manifest.json`
    /// when `app` is provided and no external server is pinned, otherwise routes to
    /// `mcp.servers`, negotiates format, reads (or reuses cached), and decides trust.
    pub async fn resolve_with_app(
        &self,
        cfg: &McpConfig,
        app: Option<&crate::config::AppConfig>,
        q: &McpAppQuery,
    ) -> Result<ResolvedEmbed, McpAppError> {
        if cfg.embeds.resolver == McpResolverKind::Host {
            return Err(McpAppError::new(
                StatusCode::NOT_FOUND,
                "policy",
                "server-side resolution is off (`mcp.embeds.resolver` is \"host\")",
            ));
        }

        if let Some(app_cfg) = app {
            let explicit_local = q.server.as_deref() == Some(LOCAL_BUNDLE_SERVER)
                && !cfg.servers.contains_key(LOCAL_BUNDLE_SERVER);
            if q.server.is_none() || explicit_local {
                match read_local_bundle_entry(&app_cfg.dist_dir(), &q.uri)? {
                    Some(local) => {
                        let candidates = candidate_formats(cfg, None, &q.accept)?;
                        let format = select_negotiated_format(
                            &candidates,
                            &local.resource,
                            &q.accept,
                            LOCAL_BUNDLE_SERVER,
                        )?;
                        let trusted =
                            local.route.as_deref().is_some_and(|r| app_cfg.is_route_trusted(r));
                        return Ok(ResolvedEmbed {
                            server: LOCAL_BUNDLE_SERVER.to_string(),
                            uri: q.uri.clone(),
                            format,
                            trusted,
                            resource: Arc::new(local.resource),
                        });
                    }
                    None if explicit_local => {
                        return Err(McpAppError::new(
                            StatusCode::NOT_FOUND,
                            "resolve",
                            format!("no local MCP App bundle exports `{}`", q.uri),
                        ));
                    }
                    None => {}
                }
            }
        }

        let server = cfg.route(q.server.as_deref(), &q.uri).map_err(|e| match e {
            McpRouteError::UnknownServer(_) | McpRouteError::NoRoute => {
                McpAppError::new(StatusCode::NOT_FOUND, "resolve", e.to_string())
            }
        })?;
        let candidates = candidate_formats(cfg, Some(server), &q.accept)?;
        let resource = self.fetch(cfg, server, &q.uri).await?;
        let format = select_negotiated_format(&candidates, &resource, &q.accept, &server.name)?;
        Ok(ResolvedEmbed {
            server: server.name.clone(),
            uri: q.uri.clone(),
            format,
            trusted: cfg.is_embed_trusted(&server.name, &q.uri),
            resource,
        })
    }

    /// Reads `uri` from `server`, from the cache when fresh.
    async fn fetch(
        &self,
        cfg: &McpConfig,
        server: &McpServerConfig,
        uri: &str,
    ) -> Result<Arc<McpAppResource>, McpAppError> {
        let ttl = Duration::from_secs(cfg.embeds.cache_ttl_seconds);
        // The whole server entry is part of the key, so editing it (URL,
        // headers, credential) never serves a stale read.
        let key: CacheKey = (format!("{server:?}"), uri.to_string());
        if let Some(hit) = self.cached(&key, ttl) {
            return Ok(hit);
        }
        let gate = {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            inflight.entry(key.clone()).or_default().clone()
        };
        // Drops the in-flight entry once its last waiter leaves, even when the
        // request is cancelled mid-read.
        let _cleanup = InflightCleanup { service: self, key: &key, gate: &gate };
        async {
            let _single_flight = gate.lock().await;
            if let Some(hit) = self.cached(&key, ttl) {
                return Ok(hit);
            }
            let resource = Arc::new(self.read_upstream(cfg, server, uri).await?);
            if !ttl.is_zero() {
                self.store(key.clone(), resource.clone(), ttl);
            }
            Ok(resource)
        }
        .await
    }

    fn cached(&self, key: &CacheKey, ttl: Duration) -> Option<Arc<McpAppResource>> {
        if ttl.is_zero() {
            return None;
        }
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.get(key).filter(|e| e.at.elapsed() < ttl).map(|e| e.resource.clone())
    }

    fn store(&self, key: CacheKey, resource: Arc<McpAppResource>, ttl: Duration) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.retain(|_, e| e.at.elapsed() < ttl);
        }
        while cache.len() >= MAX_CACHE_ENTRIES {
            let Some(oldest) = cache.iter().min_by_key(|(_, e)| e.at).map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(key, CacheEntry { at: Instant::now(), resource });
    }

    fn semaphore(&self, permits: usize) -> Arc<Semaphore> {
        let mut limiter = self.limiter.lock().unwrap_or_else(|e| e.into_inner());
        if limiter.0 != permits {
            *limiter = (permits, Arc::new(Semaphore::new(permits)));
        }
        limiter.1.clone()
    }

    async fn read_upstream(
        &self,
        cfg: &McpConfig,
        server: &McpServerConfig,
        uri: &str,
    ) -> Result<McpAppResource, McpAppError> {
        let timeout = Duration::from_millis(cfg.embeds.timeout_ms);
        let deadline = Instant::now() + timeout;
        let timed_out = || {
            McpAppError::new(
                StatusCode::GATEWAY_TIMEOUT,
                "resolve",
                "the MCP server did not answer in time",
            )
        };
        let semaphore = self.semaphore(cfg.embeds.max_concurrent);
        let permit = tokio::time::timeout(timeout, semaphore.acquire_owned())
            .await
            .map_err(|_| timed_out())?
            .map_err(|_| McpAppError::new(StatusCode::BAD_GATEWAY, "resolve", "resolver closed"))?;
        let bearer_token = match &server.credential_provider {
            Some(provider) => Some(self.credentials.bearer_token(provider).ok_or_else(|| {
                McpAppError::new(
                    StatusCode::BAD_GATEWAY,
                    "resolve",
                    format!(
                        "credential provider `{provider}` has no credential for MCP server `{}`",
                        server.name
                    ),
                )
            })?),
            None => None,
        };
        let target =
            McpTarget { url: server.url.clone(), headers: server.headers.clone(), bearer_token };
        let uri_owned = uri.to_string();
        // The permit moves into the blocking read, so a read abandoned at the
        // deadline still counts against `max_concurrent` until it stops.
        let task = tokio::task::spawn_blocking(
            move || -> Result<(Value, Option<Value>), McpClientError> {
                let _permit = permit;
                let primary = client::read_resource(&target, &uri_owned, deadline)?;
                let secondary = match find_secondary_pb_variant_uri(&primary) {
                    Some(sec_uri) if sec_uri != uri_owned && validate_ui_uri(&sec_uri).is_ok() => {
                        client::read_resource(&target, &sec_uri, deadline).ok()
                    }
                    _ => None,
                };
                Ok((primary, secondary))
            },
        );
        let left = deadline.saturating_duration_since(Instant::now());
        let (result, secondary) = tokio::time::timeout(left + Duration::from_millis(250), task)
            .await
            .map_err(|_| timed_out())?
            .map_err(|_| {
                McpAppError::new(StatusCode::BAD_GATEWAY, "resolve", "the MCP read failed")
            })?
            .map_err(McpAppError::from_client)?;
        select_resource_content(&result, secondary.as_ref())
    }
}

struct LocalBundleResolved {
    route: Option<String>,
    resource: McpAppResource,
}

fn read_local_bundle_entry(
    dist_dir: &Path,
    uri: &str,
) -> Result<Option<LocalBundleResolved>, McpAppError> {
    let mcp_apps_dir = dist_dir.join("_aether").join("mcp_apps");
    let manifest_path = mcp_apps_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
        McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "resolve",
            format!("failed to read local MCP Apps manifest: {e}"),
        )
    })?;
    let entries: Vec<Value> = serde_json::from_str(&raw).map_err(|e| {
        McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "resolve",
            format!("invalid local MCP Apps manifest: {e}"),
        )
    })?;
    let Some(entry) = entries.iter().find(|e| e.get("uri").and_then(Value::as_str) == Some(uri))
    else {
        return Ok(None);
    };
    let canon_root = std::fs::canonicalize(&mcp_apps_dir).map_err(|e| {
        McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "resolve",
            format!("failed to canonicalize local MCP Apps directory: {e}"),
        )
    })?;
    let read_confined = |rel: &str| -> Result<Vec<u8>, McpAppError> {
        let clean = rel.trim_start_matches('/');
        if clean.is_empty() {
            return Err(McpAppError::new(
                StatusCode::BAD_GATEWAY,
                "resolve",
                "local MCP App bundle path is empty",
            ));
        }
        let candidate = mcp_apps_dir.join(clean);
        let canon = std::fs::canonicalize(&candidate).map_err(|_| {
            McpAppError::new(
                StatusCode::NOT_FOUND,
                "resolve",
                format!("local MCP App asset `{clean}` does not exist"),
            )
        })?;
        if !canon.starts_with(&canon_root) || !canon.is_file() {
            return Err(McpAppError::new(
                StatusCode::BAD_GATEWAY,
                "policy",
                "local MCP App asset path escapes `_aether/mcp_apps`",
            ));
        }
        let bytes = std::fs::read(&canon).map_err(|e| {
            McpAppError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "resolve",
                format!("failed to read local MCP App asset: {e}"),
            )
        })?;
        if bytes.len() > MAX_RESOURCE_BYTES {
            return Err(McpAppError::new(
                StatusCode::BAD_GATEWAY,
                "resolve",
                format!("the resource is larger than {MAX_RESOURCE_BYTES} bytes"),
            ));
        }
        Ok(bytes)
    };

    let html = match entry.get("path").and_then(Value::as_str) {
        Some(path) if entry.get("mimeType").and_then(Value::as_str).is_none_or(is_mcp_app_html) => {
            Some(read_confined(path)?)
        }
        _ => None,
    };
    let mut pb = match entry.get("path").and_then(Value::as_str) {
        Some(path) if entry.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb) => {
            Some(read_confined(path)?)
        }
        _ => None,
    };
    if pb.is_none() {
        if let Some(variants) = entry
            .get("_meta")
            .and_then(|m| m.get(AETHER_VARIANTS_META_KEY))
            .and_then(Value::as_array)
        {
            for variant in variants {
                if variant.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb) {
                    if let Some(vpath) = variant.get("path").and_then(Value::as_str) {
                        pb = Some(read_confined(vpath)?);
                        break;
                    }
                }
            }
        }
    }
    let parsed_screen = match &pb {
        Some(bytes) => Some(validate_pb_screen(bytes)?),
        None => None,
    };
    if html.is_none() && pb.is_none() {
        return Err(McpAppError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "format",
            format!(
                "local MCP App `{uri}` has neither `{MCP_APP_HTML_MIME_TYPE}` nor `{MCP_APP_AETHER_PB_MIME_TYPE}` content"
            ),
        ));
    }
    let meta = match entry.pointer("/_meta/ui") {
        Some(ui) => UiMeta::from_ui_value(Some(ui)),
        None => parsed_screen
            .as_ref()
            .and_then(|s| {
                let view = s.as_view();
                view.has_mcp_app_meta().then(|| UiMeta::from_proto_meta(view.mcp_app_meta()))
            })
            .unwrap_or_default(),
    };
    let content_hash = compute_resource_hash(html.as_deref(), pb.as_deref(), &meta);
    let route = entry.get("route").and_then(Value::as_str).map(str::to_string);
    Ok(Some(LocalBundleResolved {
        route,
        resource: McpAppResource { html, pb, meta, content_hash },
    }))
}

/// Stage 1 negotiation (pre-fetch): filters the client's `accept` preference list
/// against `mcp.embeds.accepted_formats` and the server's `formats`.
fn candidate_formats(
    cfg: &McpConfig,
    server: Option<&McpServerConfig>,
    accept: &[String],
) -> Result<Vec<McpAppFormat>, McpAppError> {
    let requested: Vec<McpAppFormat> = if accept.is_empty() {
        vec![McpAppFormat::Html]
    } else {
        accept.iter().filter_map(|a| McpAppFormat::parse(a)).collect()
    };
    let mut out: Vec<McpAppFormat> = Vec::new();
    for f in requested {
        if cfg.embeds.accepts(f) && server.is_none_or(|s| s.serves(f)) && !out.contains(&f) {
            out.push(f);
        }
    }
    if out.is_empty() {
        let srv_name = server.map(|s| s.name.as_str()).unwrap_or(LOCAL_BUNDLE_SERVER);
        return Err(McpAppError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "format",
            format!(
                "no acceptable format: requested [{}], and MCP server `{srv_name}` has no format \
                 allowed by both `mcp.embeds.accepted_formats` and its `formats`",
                accept.join(", "),
            ),
        ));
    }
    Ok(out)
}

/// Stage 2 negotiation (post-fetch): picks the first candidate format the fetched
/// resource can satisfy (`aether` requires `.pb`; `html` accepts HTML or transcodes `.pb`).
fn select_negotiated_format(
    candidates: &[McpAppFormat],
    resource: &McpAppResource,
    accept: &[String],
    server_name: &str,
) -> Result<McpAppFormat, McpAppError> {
    candidates
        .iter()
        .copied()
        .find(|f| match f {
            McpAppFormat::Aether => resource.pb.is_some(),
            McpAppFormat::Html => resource.html.is_some() || resource.pb.is_some(),
        })
        .ok_or_else(|| {
            McpAppError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "format",
                format!(
                    "no acceptable format: requested [{}], and resource from MCP server \
                     `{server_name}` does not carry a matching payload",
                    accept.join(", "),
                ),
            )
        })
}

/// Whether a MIME type is `<expected_type>;profile=mcp-app` (case- and
/// whitespace-insensitive, quoted or not).
fn has_mcp_app_profile(mime: &str, expected_type: &str) -> bool {
    let mut parts = mime.split(';').map(str::trim);
    if !parts.next().is_some_and(|t| t.eq_ignore_ascii_case(expected_type)) {
        return false;
    }
    parts.any(|p| {
        p.split_once('=').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("profile")
                && v.trim().trim_matches('"').eq_ignore_ascii_case("mcp-app")
        })
    })
}

fn is_mcp_app_html(mime: &str) -> bool {
    has_mcp_app_profile(mime, "text/html")
}

fn is_mcp_app_pb(mime: &str) -> bool {
    has_mcp_app_profile(mime, "application/x-aether-pb")
}

fn find_secondary_pb_variant_uri(result: &Value) -> Option<String> {
    let contents = result.get("contents").and_then(Value::as_array)?;
    if contents.iter().any(|c| c.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb))
    {
        return None;
    }
    let check_variants = |meta: &Value| -> Option<String> {
        let variants = meta.get(AETHER_VARIANTS_META_KEY)?.as_array()?;
        for v in variants {
            if v.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb) {
                if v.get("blob").and_then(Value::as_str).is_some() {
                    return None;
                }
                if let Some(u) = v.get("uri").and_then(Value::as_str) {
                    return Some(u.trim().to_string());
                }
            }
        }
        None
    };
    for entry in contents {
        if let Some(meta) = entry.get("_meta") {
            if let Some(u) = check_variants(meta) {
                return Some(u);
            }
        }
    }
    result.get("_meta").and_then(check_variants)
}

fn decode_entry_bytes(entry: &Value, require_blob_only: bool) -> Result<Vec<u8>, McpAppError> {
    let bytes = if !require_blob_only && entry.get("text").and_then(Value::as_str).is_some() {
        entry.get("text").and_then(Value::as_str).unwrap_or_default().as_bytes().to_vec()
    } else if let Some(blob) = entry.get("blob").and_then(Value::as_str) {
        base64::engine::general_purpose::STANDARD.decode(blob.trim()).map_err(|_| {
            McpAppError::new(
                StatusCode::BAD_GATEWAY,
                "resolve",
                "the resource's `blob` is not base64",
            )
        })?
    } else if require_blob_only {
        return Err(McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "resolve",
            "the `.pb` resource content has no base64 `blob`",
        ));
    } else {
        return Err(McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "resolve",
            "the resource content has neither `text` nor `blob`",
        ));
    };
    if bytes.len() > MAX_RESOURCE_BYTES {
        return Err(McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "resolve",
            format!("the resource is larger than {MAX_RESOURCE_BYTES} bytes"),
        ));
    }
    Ok(bytes)
}

fn validate_pb_screen(pb_bytes: &[u8]) -> Result<layout_rust_proto::UIScreen, McpAppError> {
    if pb_bytes.is_empty() {
        return Err(McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "format",
            "the `.pb` MCP App resource is empty",
        ));
    }
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(pb_bytes).map_err(|e| {
        McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "format",
            format!("the `.pb` MCP App resource is malformed: {e}"),
        )
    })?;
    if !screen.as_view().has_root() {
        return Err(McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "format",
            "the `.pb` MCP App resource has no `UIScreen.root`",
        ));
    }
    Ok(screen)
}

fn extract_inline_variant_pb(meta: &Value) -> Result<Option<Vec<u8>>, McpAppError> {
    let Some(variants) = meta.get(AETHER_VARIANTS_META_KEY).and_then(Value::as_array) else {
        return Ok(None);
    };
    for v in variants {
        if v.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb) {
            if let Some(blob) = v.get("blob").and_then(Value::as_str) {
                let bytes = base64::engine::general_purpose::STANDARD.decode(blob.trim()).map_err(
                    |_| {
                        McpAppError::new(
                            StatusCode::BAD_GATEWAY,
                            "resolve",
                            "the `.pb` variant's `blob` is not base64",
                        )
                    },
                )?;
                if bytes.len() > MAX_RESOURCE_BYTES {
                    return Err(McpAppError::new(
                        StatusCode::BAD_GATEWAY,
                        "resolve",
                        format!("the resource is larger than {MAX_RESOURCE_BYTES} bytes"),
                    ));
                }
                return Ok(Some(bytes));
            }
        }
    }
    Ok(None)
}

fn compute_resource_hash(html: Option<&[u8]>, pb: Option<&[u8]>, meta: &UiMeta) -> String {
    let mut h = Sha256::new();
    if let Some(html_bytes) = html {
        h.update(b"html\0");
        h.update((html_bytes.len() as u64).to_le_bytes());
        h.update(html_bytes);
        h.update([0u8]);
    }
    if let Some(pb_bytes) = pb {
        h.update(b"pb\0");
        h.update((pb_bytes.len() as u64).to_le_bytes());
        h.update(pb_bytes);
        h.update([0u8]);
    }
    h.update(b"meta\0");
    h.update(meta.to_json().to_string().as_bytes());
    hex(&h.finalize())
}

/// Extracts HTML and/or `.pb` payloads from a `resources/read` result (plus an
/// optional secondary variant `resources/read` result) and sanitizes `_meta.ui`.
fn select_resource_content(
    result: &Value,
    secondary: Option<&Value>,
) -> Result<McpAppResource, McpAppError> {
    let unsupported = || {
        McpAppError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "format",
            format!(
                "the resource has neither `{MCP_APP_HTML_MIME_TYPE}` nor `{MCP_APP_AETHER_PB_MIME_TYPE}` content"
            ),
        )
    };
    let contents = result.get("contents").and_then(Value::as_array).ok_or_else(unsupported)?;
    let html_entry = contents
        .iter()
        .find(|c| c.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_html));
    let pb_entry = contents
        .iter()
        .find(|c| c.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb));

    let html = match html_entry {
        Some(entry) => Some(decode_entry_bytes(entry, false)?),
        None => None,
    };
    let mut pb = match pb_entry {
        Some(entry) => Some(decode_entry_bytes(entry, true)?),
        None => None,
    };

    if pb.is_none() {
        if let Some(entry_meta) = html_entry.and_then(|e| e.get("_meta")) {
            pb = extract_inline_variant_pb(entry_meta)?;
        }
    }
    if pb.is_none() {
        if let Some(top_meta) = result.get("_meta") {
            pb = extract_inline_variant_pb(top_meta)?;
        }
    }
    if pb.is_none() {
        if let Some(sec) = secondary {
            if let Some(sec_contents) = sec.get("contents").and_then(Value::as_array) {
                if let Some(sec_pb_entry) = sec_contents
                    .iter()
                    .find(|c| c.get("mimeType").and_then(Value::as_str).is_some_and(is_mcp_app_pb))
                {
                    pb = Some(decode_entry_bytes(sec_pb_entry, true)?);
                }
            }
        }
    }

    if html.is_none() && pb.is_none() {
        return Err(unsupported());
    }

    let parsed_screen = match &pb {
        Some(bytes) => Some(validate_pb_screen(bytes)?),
        None => None,
    };

    let ui_val = html_entry
        .and_then(|e| e.pointer("/_meta/ui"))
        .or_else(|| pb_entry.and_then(|e| e.pointer("/_meta/ui")))
        .or_else(|| result.pointer("/_meta/ui"))
        .or_else(|| secondary.and_then(|s| s.pointer("/_meta/ui")));

    let meta = match ui_val {
        Some(ui) => UiMeta::from_ui_value(Some(ui)),
        None => parsed_screen
            .as_ref()
            .and_then(|s| {
                let view = s.as_view();
                view.has_mcp_app_meta().then(|| UiMeta::from_proto_meta(view.mcp_app_meta()))
            })
            .unwrap_or_default(),
    };

    let content_hash = compute_resource_hash(html.as_deref(), pb.as_deref(), &meta);
    Ok(McpAppResource { html, pb, meta, content_hash })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The resolve endpoint's response.
pub fn resolve_response(result: Result<ResolvedEmbed, McpAppError>) -> Response {
    match result {
        Ok(resolved) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            resolved.to_json().to_string(),
        )
            .into_response(),
        Err(e) => e.into_response(),
    }
}

/// The proxy endpoint's response: either raw `.pb` (`format == Aether`) or HTML
/// (`format == Html`, transcoding `.pb` when no HTML companion was shipped)
/// under its CSP. Cacheable for `cache_ttl_seconds` only when `requested_version`
/// names exactly this response.
pub fn content_response(
    result: Result<ResolvedEmbed, McpAppError>,
    requested_version: Option<&str>,
    cache_ttl_seconds: u64,
) -> Response {
    let resolved = match result {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let cache_control = if requested_version == Some(resolved.version().as_str()) {
        if cache_ttl_seconds == 0 {
            "no-cache".to_string()
        } else {
            format!("public, max-age={cache_ttl_seconds}, immutable")
        }
    } else {
        "no-store".to_string()
    };

    let (body_bytes, content_type, csp) = match resolved.format {
        McpAppFormat::Aether => {
            let Some(pb_bytes) = resolved.resource.pb.clone() else {
                return McpAppError::new(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "format",
                    format!("the resource has no `{MCP_APP_AETHER_PB_MIME_TYPE}` content"),
                )
                .into_response();
            };
            (pb_bytes, MCP_APP_AETHER_PB_MIME_TYPE, "default-src 'none'; sandbox".to_string())
        }
        McpAppFormat::Html => {
            let html_bytes = match &resolved.resource.html {
                Some(html) => html.clone(),
                None => match &resolved.resource.pb {
                    Some(pb) => match transcode::transcode_pb_to_mcp_app_html(
                        pb,
                        &resolved.resource.meta,
                        resolved.trusted,
                    ) {
                        Ok(bytes) => bytes,
                        Err(err) => return err.into_response(),
                    },
                    None => {
                        return McpAppError::new(
                            StatusCode::UNSUPPORTED_MEDIA_TYPE,
                            "format",
                            format!("the resource has no `{MCP_APP_HTML_MIME_TYPE}` content"),
                        )
                        .into_response();
                    }
                },
            };
            (html_bytes, MCP_APP_HTML_MIME_TYPE, resolved.resource.meta.content_security_policy())
        }
    };

    let Ok(csp_value) = HeaderValue::from_str(&csp) else {
        // Unreachable with sanitized domains; fail closed regardless.
        return McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "policy",
            "the resource's CSP is invalid",
        )
        .into_response();
    };
    let mut res = (StatusCode::OK, body_bytes).into_response();
    let headers = res.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CONTENT_SECURITY_POLICY, csp_value);
    headers.insert(
        header::HeaderName::from_static(TRUST_HEADER),
        HeaderValue::from_static(if resolved.trusted { "trusted" } else { "untrusted" }),
    );
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if let Ok(v) = HeaderValue::from_str(&cache_control) {
        headers.insert(header::CACHE_CONTROL, v);
    }
    res
}

/// Handles `/_aether/api/v1/mcp_apps/resolve` against `cfg`.
pub async fn handle_resolve(
    service: &McpAppService,
    cfg: &Result<McpConfig, String>,
    pairs: &[(String, String)],
) -> Response {
    handle_resolve_with_app(service, cfg, None, pairs).await
}

/// Handles `/_aether/api/v1/mcp_apps/resolve` with optional local app bundle lookup.
pub async fn handle_resolve_with_app(
    service: &McpAppService,
    cfg: &Result<McpConfig, String>,
    app: Option<&crate::config::AppConfig>,
    pairs: &[(String, String)],
) -> Response {
    let cfg = match cfg {
        Ok(cfg) => cfg,
        Err(e) => return invalid_config(e).into_response(),
    };
    let q = match McpAppQuery::from_pairs(pairs) {
        Ok(q) => q,
        Err(e) => return e.into_response(),
    };
    resolve_response(service.resolve_with_app(cfg, app, &q).await)
}

/// Handles `/_aether/api/v1/mcp_apps/resource` against `cfg`.
pub async fn handle_content(
    service: &McpAppService,
    cfg: &Result<McpConfig, String>,
    pairs: &[(String, String)],
) -> Response {
    handle_content_with_app(service, cfg, None, pairs).await
}

/// Handles `/_aether/api/v1/mcp_apps/resource` with optional local app bundle lookup.
pub async fn handle_content_with_app(
    service: &McpAppService,
    cfg: &Result<McpConfig, String>,
    app: Option<&crate::config::AppConfig>,
    pairs: &[(String, String)],
) -> Response {
    let cfg = match cfg {
        Ok(cfg) => cfg,
        Err(e) => return invalid_config(e).into_response(),
    };
    let mut q = match McpAppQuery::from_pairs(pairs) {
        Ok(q) => q,
        Err(e) => return e.into_response(),
    };
    let requested_format = q.format.unwrap_or(McpAppFormat::Html);
    q.accept = vec![requested_format.as_str().to_string()];
    let result = service.resolve_with_app(cfg, app, &q).await;
    content_response(result, q.version.as_deref(), cfg.embeds.cache_ttl_seconds)
}

/// A malformed `mcp` section: the details go to the server log (and the
/// bundler refuses to build), not to the client.
fn invalid_config(e: &str) -> McpAppError {
    crate::aether_log!("❌ [MCP Apps] aether_app_config.json: {}", e);
    McpAppError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "resolve",
        "the app's `mcp` configuration is invalid",
    )
}
