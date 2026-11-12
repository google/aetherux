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

//! `server.auth` in `aether_app_config.json`: the server's [`Authenticator`],
//! configured rather than coded, so no app edits the server binary.
//!
//! ```json
//! "server": {
//!   "auth": {
//!     "verifier": { "type": "session_endpoint", "url": "https://api.example.com/aether/session" },
//!     "principal": { "id": "user.id", "display_name": "user.name" },
//!     "protected_routes": ["/account/**"],
//!     "public_routes": ["/", "/legal/**"],
//!     "require": "none",
//!     "cache": { "ttl_secs": 30, "max_entries": 10000 },
//!     "on_verifier_error": "unavailable"
//!   }
//! }
//! ```
//!
//! Verifiers: `session_endpoint` (the app's backend answers for its sessions),
//! `trusted_header` (identity from a fronting proxy, anchored by a shared
//! secret) and `static` (development only, principals in `auth.dev.json`).
//! Secrets are `{"env": "NAME"}` or `{"file": "path"}`, never literals.
//!
//! A configuration error stops the server at startup
//! ([`validate_app_config`]). If one appears later (the dev server reloads the
//! config), every route that is not exempt answers `503` until it is fixed:
//! a broken verifier never opens protected routes.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::http::{HeaderMap, HeaderName};
use serde_json::{Map, Value};

use super::cache::CachingAuthenticator;
use super::routes::RouteGlob;
use super::verifiers::{
    PrincipalMapping, SessionEndpointAuthenticator, TrustedHeaderAuthenticator, TrustedHeaders,
};
use super::{AuthError, Authenticator, Principal, StaticCredentialsAuthenticator};
use crate::config::AppConfig;
use crate::state::ServerState;

/// Where and how the config is being built: dev servers allow the `static`
/// verifier and plain-http verifier URLs.
#[derive(Clone, Debug)]
pub struct BuildContext {
    pub dev_mode: bool,
    pub base_dir: std::path::PathBuf,
}

impl BuildContext {
    pub fn for_server(mode: &str, app_cfg: &AppConfig) -> Self {
        Self { dev_mode: is_dev_mode(mode), base_dir: app_cfg.base_dir.clone() }
    }
}

/// Whether the server `--mode` is a development mode (the default).
pub fn is_dev_mode(mode: &str) -> bool {
    matches!(mode, "development" | "debug" | "dev" | "")
}

/// Which routes need a signed-in principal when no list names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Require {
    None,
    All,
}

/// The configured authenticator: a verifier plus `server.auth`'s route rules.
pub struct ConfiguredAuthenticator {
    inner: Arc<dyn Authenticator>,
    require: Require,
    public: Vec<RouteGlob>,
    protected: Vec<RouteGlob>,
    unavailable_is_unauthenticated: bool,
    verifier_kind: &'static str,
}

impl ConfiguredAuthenticator {
    pub fn verifier_kind(&self) -> &'static str {
        self.verifier_kind
    }
}

#[async_trait::async_trait]
impl Authenticator for ConfiguredAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        match self.inner.authenticate(headers).await {
            Err(AuthError::Unavailable(detail)) if self.unavailable_is_unauthenticated => {
                Err(AuthError::Unauthenticated(detail))
            }
            other => other,
        }
    }

    /// Exempt routes (errors, login, built-ins) first, then `public_routes`,
    /// then `protected_routes`, then `require`.
    fn requires_auth(&self, route: &str, app_cfg: &AppConfig) -> bool {
        if app_cfg.is_auth_exempt_route(route) {
            return false;
        }
        if self.public.iter().any(|g| g.matches(route)) {
            return false;
        }
        if self.protected.iter().any(|g| g.matches(route)) {
            return true;
        }
        self.require == Require::All
    }
}

/// Stands in for an authenticator whose config is invalid: every route that
/// is not exempt answers `503`, so nothing protected opens.
struct MisconfiguredAuthenticator;

#[async_trait::async_trait]
impl Authenticator for MisconfiguredAuthenticator {
    async fn authenticate(&self, _headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        Err(AuthError::unavailable("server.auth is misconfigured"))
    }

    fn requires_auth(&self, route: &str, app_cfg: &AppConfig) -> bool {
        !app_cfg.is_auth_exempt_route(route)
    }
}

/// Builds the authenticator `server.auth` describes, or every problem found.
pub fn build(raw: &Value, ctx: &BuildContext) -> Result<ConfiguredAuthenticator, Vec<String>> {
    let mut errors = Vec::new();
    let Some(obj) = raw.as_object() else {
        return Err(vec!["`server.auth` must be an object".to_string()]);
    };
    check_keys(
        obj,
        "server.auth",
        &[
            "verifier",
            "principal",
            "require",
            "protected_routes",
            "public_routes",
            "cache",
            "on_verifier_error",
            "route_data",
        ],
        &mut errors,
    );
    if obj.contains_key("route_data") {
        errors.push(
            "`server.auth.route_data` is not supported yet; seed route data from your data \
             endpoints"
                .to_string(),
        );
    }

    let mapping = parse_principal(obj.get("principal"), &mut errors);
    let require = match obj.get("require").and_then(Value::as_str) {
        None if obj.get("require").is_none() => Require::None,
        Some("none") => Require::None,
        Some("all") => Require::All,
        _ => {
            errors.push("`server.auth.require` must be \"none\" or \"all\"".to_string());
            Require::None
        }
    };
    let public = parse_globs(obj.get("public_routes"), "server.auth.public_routes", &mut errors);
    let protected =
        parse_globs(obj.get("protected_routes"), "server.auth.protected_routes", &mut errors);
    for p in &protected {
        if public.iter().any(|q| q.as_str() == p.as_str()) {
            errors.push(format!(
                "route pattern \"{}\" is in both `public_routes` and `protected_routes`",
                p.as_str()
            ));
        }
    }
    let unavailable_is_unauthenticated = match obj.get("on_verifier_error") {
        None => false,
        Some(Value::String(s)) if s == "unavailable" => false,
        Some(Value::String(s)) if s == "unauthenticated" => true,
        Some(_) => {
            errors.push(
                "`server.auth.on_verifier_error` must be \"unavailable\" or \"unauthenticated\""
                    .to_string(),
            );
            false
        }
    };
    let (ttl, max_entries) = parse_cache(obj.get("cache"), &mut errors);

    let verifier = match obj.get("verifier") {
        None => {
            errors.push("`server.auth.verifier` is required".to_string());
            None
        }
        Some(v) => build_verifier(v, &mapping, ttl, max_entries, ctx, &mut errors),
    };

    match verifier {
        Some((inner, verifier_kind)) if errors.is_empty() => Ok(ConfiguredAuthenticator {
            inner,
            require,
            public,
            protected,
            unavailable_is_unauthenticated,
            verifier_kind,
        }),
        _ => Err(errors),
    }
}

fn build_verifier(
    raw: &Value,
    mapping: &PrincipalMapping,
    ttl: Duration,
    max_entries: usize,
    ctx: &BuildContext,
    errors: &mut Vec<String>,
) -> Option<(Arc<dyn Authenticator>, &'static str)> {
    let Some(obj) = raw.as_object() else {
        errors.push("`server.auth.verifier` must be an object with a `type`".to_string());
        return None;
    };
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "session_endpoint" => {
            check_keys(
                obj,
                "server.auth.verifier",
                &["type", "url", "forward_headers", "timeout_ms"],
                errors,
            );
            let url = obj.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
            check_verifier_url(&url, ctx, errors);
            let forward_headers = match obj.get("forward_headers") {
                None => vec![axum::http::header::COOKIE, axum::http::header::AUTHORIZATION],
                Some(v) => parse_header_list(v, "server.auth.verifier.forward_headers", errors),
            };
            if forward_headers.is_empty() {
                errors.push("`server.auth.verifier.forward_headers` must not be empty".to_string());
            }
            let timeout_ms = match obj.get("timeout_ms") {
                None => 1500,
                Some(v) => match v.as_u64() {
                    Some(ms) if (1..=30_000).contains(&ms) => ms,
                    _ => {
                        errors.push(
                            "`server.auth.verifier.timeout_ms` must be 1..=30000".to_string(),
                        );
                        1500
                    }
                },
            };
            let endpoint = SessionEndpointAuthenticator::new(
                url,
                forward_headers.clone(),
                Duration::from_millis(timeout_ms),
                mapping.clone(),
            );
            let cached =
                CachingAuthenticator::new(Arc::new(endpoint), forward_headers, ttl, max_entries);
            Some((Arc::new(cached), "session_endpoint"))
        }
        "trusted_header" => {
            check_keys(
                obj,
                "server.auth.verifier",
                &[
                    "type",
                    "id_header",
                    "email_header",
                    "name_header",
                    "avatar_header",
                    "strip_prefix",
                    "proxy_secret",
                ],
                errors,
            );
            let header = |key: &str, required: bool, errors: &mut Vec<String>| match obj.get(key) {
                None if !required => None,
                Some(Value::String(s)) => match HeaderName::from_bytes(s.trim().as_bytes()) {
                    Ok(h) => Some(h),
                    Err(_) => {
                        errors.push(format!("`server.auth.verifier.{key}` is not a header name"));
                        None
                    }
                },
                _ => {
                    errors.push(format!("`server.auth.verifier.{key}` must be a header name"));
                    None
                }
            };
            let id = header("id_header", true, errors);
            let email = header("email_header", false, errors);
            let display_name = header("name_header", false, errors);
            let avatar_url = header("avatar_header", false, errors);
            let strip_prefix = obj.get("strip_prefix").and_then(Value::as_str).map(str::to_string);
            // The trust anchor: without it anyone could send identity headers.
            let anchor = match obj.get("proxy_secret").and_then(Value::as_object) {
                None => {
                    errors.push(
                        "`server.auth.verifier.proxy_secret` ({\"header\": .., \"value\": \
                         {\"env\": ..}}) is required: without a trust anchor any client could \
                         send the identity headers"
                            .to_string(),
                    );
                    None
                }
                Some(ps) => {
                    let name = ps
                        .get("header")
                        .and_then(Value::as_str)
                        .and_then(|h| HeaderName::from_bytes(h.trim().as_bytes()).ok());
                    if name.is_none() {
                        errors.push(
                            "`server.auth.verifier.proxy_secret.header` must be a header name"
                                .to_string(),
                        );
                    }
                    let value = resolve_secret(
                        ps.get("value"),
                        "server.auth.verifier.proxy_secret.value",
                        ctx,
                        errors,
                    );
                    if let Some(ref v) = value {
                        if v.len() < 16 {
                            errors.push(
                                "`server.auth.verifier.proxy_secret.value` must be at least 16 \
                                 characters"
                                    .to_string(),
                            );
                        }
                    }
                    name.zip(value)
                }
            };
            let (id, (secret_header, secret_value)) = (id?, anchor?);
            let auth = TrustedHeaderAuthenticator::new(
                TrustedHeaders { id, email, display_name, avatar_url },
                secret_header,
                secret_value,
                strip_prefix,
            );
            Some((Arc::new(auth), "trusted_header"))
        }
        "static" => {
            check_keys(obj, "server.auth.verifier", &["type", "file"], errors);
            if !ctx.dev_mode {
                errors.push(
                    "the `static` verifier is for development only; the production server \
                     refuses it (use `session_endpoint` or `trusted_header`)"
                        .to_string(),
                );
                return None;
            }
            let file = obj.get("file").and_then(Value::as_str).unwrap_or("auth.dev.json");
            let auth = load_dev_principals(&ctx.base_dir.join(file), errors)?;
            Some((Arc::new(auth), "static"))
        }
        "jwt" => {
            errors.push(
                "the `jwt` verifier is not supported yet; use `session_endpoint` and verify the \
                 token in your backend"
                    .to_string(),
            );
            None
        }
        other => {
            errors.push(format!(
                "`server.auth.verifier.type` must be \"session_endpoint\", \"trusted_header\" or \
                 \"static\" (got \"{other}\")"
            ));
            None
        }
    }
}

fn check_keys(obj: &Map<String, Value>, at: &str, allowed: &[&str], errors: &mut Vec<String>) {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            errors.push(format!("unknown key `{at}.{key}` (allowed: {})", allowed.join(", ")));
        }
    }
}

fn check_verifier_url(url: &str, ctx: &BuildContext, errors: &mut Vec<String>) {
    let lower = url.to_ascii_lowercase();
    let is_loopback = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|p| {
        lower == *p || lower.starts_with(&format!("{p}:")) || lower.starts_with(&format!("{p}/"))
    });
    if lower.starts_with("https://") && url.len() > "https://".len() {
        return;
    }
    if lower.starts_with("http://") && (ctx.dev_mode || is_loopback) {
        return;
    }
    errors.push(format!(
        "`server.auth.verifier.url` must be an https:// URL (plain http only for localhost or the \
         dev server); got \"{url}\""
    ));
}

fn parse_header_list(value: &Value, at: &str, errors: &mut Vec<String>) -> Vec<HeaderName> {
    let Some(items) = value.as_array() else {
        errors.push(format!("`{at}` must be a list of header names"));
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let parsed =
                item.as_str().and_then(|s| HeaderName::from_bytes(s.trim().as_bytes()).ok());
            if parsed.is_none() {
                errors.push(format!("`{at}` entry {item} is not a header name"));
            }
            parsed
        })
        .collect()
}

fn parse_globs(value: Option<&Value>, at: &str, errors: &mut Vec<String>) -> Vec<RouteGlob> {
    let Some(value) = value else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        errors.push(format!("`{at}` must be a list of route patterns"));
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item.as_str().map(RouteGlob::parse) {
            Some(Ok(g)) => Some(g),
            Some(Err(e)) => {
                errors.push(format!("`{at}`: {e}"));
                None
            }
            None => {
                errors.push(format!("`{at}` entry {item} must be a string"));
                None
            }
        })
        .collect()
}

fn parse_principal(value: Option<&Value>, errors: &mut Vec<String>) -> PrincipalMapping {
    let mut mapping = PrincipalMapping::default();
    let Some(value) = value else {
        return mapping;
    };
    let Some(obj) = value.as_object() else {
        errors.push("`server.auth.principal` must be an object of field paths".to_string());
        return mapping;
    };
    check_keys(
        obj,
        "server.auth.principal",
        &["id", "display_name", "email", "avatar_url", "accounts"],
        errors,
    );
    for (key, slot) in [
        ("id", &mut mapping.id),
        ("display_name", &mut mapping.display_name),
        ("email", &mut mapping.email),
        ("avatar_url", &mut mapping.avatar_url),
        ("accounts", &mut mapping.accounts),
    ] {
        match obj.get(key) {
            None => {}
            Some(Value::String(path)) if !path.trim().is_empty() => *slot = path.trim().to_string(),
            Some(_) => errors.push(format!("`server.auth.principal.{key}` must be a field path")),
        }
    }
    mapping
}

fn parse_cache(value: Option<&Value>, errors: &mut Vec<String>) -> (Duration, usize) {
    let (mut ttl, mut max) = (30u64, 10_000usize);
    if let Some(value) = value {
        match value.as_object() {
            None => errors.push("`server.auth.cache` must be an object".to_string()),
            Some(obj) => {
                check_keys(obj, "server.auth.cache", &["ttl_secs", "max_entries"], errors);
                if let Some(v) = obj.get("ttl_secs") {
                    match v.as_u64() {
                        Some(s) if s <= 3600 => ttl = s,
                        _ => errors.push("`server.auth.cache.ttl_secs` must be 0..=3600".into()),
                    }
                }
                if let Some(v) = obj.get("max_entries") {
                    match v.as_u64() {
                        Some(n) if (1..=1_000_000).contains(&n) => max = n as usize,
                        _ => errors
                            .push("`server.auth.cache.max_entries` must be 1..=1000000".into()),
                    }
                }
            }
        }
    }
    (Duration::from_secs(ttl), max)
}

/// Resolves a secret reference: `{"env": "NAME"}` or `{"file": "path"}`
/// (relative to the app directory). A literal string is refused so secrets
/// never live in the config file.
fn resolve_secret(
    value: Option<&Value>,
    at: &str,
    ctx: &BuildContext,
    errors: &mut Vec<String>,
) -> Option<String> {
    let reference = match value {
        Some(Value::Object(obj)) => obj,
        Some(Value::String(_)) => {
            errors.push(format!(
                "`{at}` must not be a literal secret: use {{\"env\": \"NAME\"}} or \
                 {{\"file\": \"path\"}} so it stays out of the repository"
            ));
            return None;
        }
        _ => {
            errors.push(format!("`{at}` must be {{\"env\": \"NAME\"}} or {{\"file\": \"path\"}}"));
            return None;
        }
    };
    let secret = if let Some(name) = reference.get("env").and_then(Value::as_str) {
        match std::env::var(name) {
            Ok(v) if !v.trim().is_empty() => Some(v.trim().to_string()),
            _ => {
                errors.push(format!("`{at}`: environment variable `{name}` is not set"));
                None
            }
        }
    } else if let Some(path) = reference.get("file").and_then(Value::as_str) {
        match std::fs::read_to_string(ctx.base_dir.join(path)) {
            Ok(v) if !v.trim().is_empty() => Some(v.trim().to_string()),
            _ => {
                errors.push(format!("`{at}`: secret file `{path}` is missing or empty"));
                None
            }
        }
    } else {
        errors.push(format!("`{at}` must be {{\"env\": \"NAME\"}} or {{\"file\": \"path\"}}"));
        None
    };
    secret
}

/// Loads the dev-only principals file:
/// `{"principals": [{"id", "display_name", "email", "avatar_url", "bearer",
/// "cookie": {"name", "value"}}]}`.
fn load_dev_principals(
    path: &std::path::Path,
    errors: &mut Vec<String>,
) -> Option<StaticCredentialsAuthenticator> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            errors.push(format!("static verifier: `{}` was not found", path.display()));
            return None;
        }
    };
    let parsed: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("static verifier: `{}` is not JSON ({e})", path.display()));
            return None;
        }
    };
    let Some(items) = parsed.get("principals").and_then(Value::as_array) else {
        errors.push(format!("static verifier: `{}` needs a `principals` list", path.display()));
        return None;
    };
    let mut auth = StaticCredentialsAuthenticator::new().with_require_auth_by_default(false);
    for item in items {
        let s = |k: &str| item.get(k).and_then(Value::as_str).map(str::to_string);
        let Some(id) = s("id").filter(|v| !v.is_empty()) else {
            errors.push("static verifier: every principal needs an `id`".to_string());
            continue;
        };
        let mut principal = Principal::new(id.clone(), s("display_name").unwrap_or(id));
        principal.email = s("email");
        principal.avatar_url = s("avatar_url");
        if let Some(token) = s("bearer") {
            auth = auth.with_bearer_token(token, principal.clone());
        }
        if let Some(cookie) = item.get("cookie") {
            let name = cookie.get("name").and_then(Value::as_str);
            let value = cookie.get("value").and_then(Value::as_str);
            if let (Some(n), Some(v)) = (name, value) {
                auth = auth.with_cookie(n, v, principal.clone());
            }
        }
    }
    Some(auth)
}

/// Checks `server.auth` in `app_cfg` for the server `mode`; the server calls
/// it at startup and refuses to start on errors. `Ok(None)` without
/// `server.auth`, else the verifier kind.
pub fn validate_app_config(
    app_cfg: &AppConfig,
    mode: &str,
) -> Result<Option<&'static str>, Vec<String>> {
    let Some(raw) = app_cfg.server.auth.as_ref() else {
        return Ok(None);
    };
    build(raw, &BuildContext::for_server(mode, app_cfg)).map(|a| Some(a.verifier_kind()))
}

type Built = (String, Arc<dyn Authenticator>);
static CONFIGURED: RwLock<Option<Built>> = RwLock::new(None);

/// The authenticator for a request: the one set on [`ServerState`] (tests and
/// embedders), else the one `server.auth` configures (rebuilt whenever the
/// config changes), else none.
pub fn resolve_authenticator(
    state: &ServerState,
    app_cfg: &AppConfig,
) -> Option<Arc<dyn Authenticator>> {
    if let Some(ref explicit) = state.authenticator {
        return Some(explicit.clone());
    }
    let raw = app_cfg.server.auth.as_ref()?;
    let fingerprint = format!("{}|{}|{}", raw, state.mode, app_cfg.base_dir.display());
    if let Ok(guard) = CONFIGURED.read() {
        if let Some((fp, auth)) = guard.as_ref() {
            if *fp == fingerprint {
                return Some(auth.clone());
            }
        }
    }
    let built: Arc<dyn Authenticator> =
        match build(raw, &BuildContext::for_server(&state.mode, app_cfg)) {
            Ok(auth) => Arc::new(auth),
            Err(errors) => {
                eprintln!(
                    "❌ [server.auth] invalid configuration; non-exempt routes answer 503:\n  - {}",
                    errors.join("\n  - ")
                );
                Arc::new(MisconfiguredAuthenticator)
            }
        };
    if let Ok(mut guard) = CONFIGURED.write() {
        *guard = Some((fingerprint, built.clone()));
    }
    Some(built)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::{AUTHORIZATION, COOKIE};
    use axum::http::HeaderValue;
    use serde_json::json;

    fn ctx(dev: bool) -> BuildContext {
        BuildContext { dev_mode: dev, base_dir: std::env::temp_dir() }
    }

    fn errs(raw: Value, dev: bool) -> String {
        build(&raw, &ctx(dev)).err().expect("expected config errors").join("\n")
    }

    #[test]
    fn session_endpoint_config_builds_with_defaults() {
        let a = build(
            &json!({
                "verifier": { "type": "session_endpoint", "url": "https://api.example.com/s" },
                "protected_routes": ["/account/**"],
                "public_routes": ["/"]
            }),
            &ctx(false),
        )
        .unwrap();
        assert_eq!(a.verifier_kind(), "session_endpoint");
        let mut app = AppConfig::default();
        app.errors.insert("401".into(), "/expired".into());
        assert!(a.requires_auth("/account/settings", &app));
        assert!(!a.requires_auth("/", &app));
        assert!(!a.requires_auth("/watch", &app));
        // The login route and error screens are exempt even if listed as protected.
        let all = build(
            &json!({
                "verifier": { "type": "session_endpoint", "url": "https://api.example.com/s" },
                "require": "all",
                "protected_routes": ["/login"]
            }),
            &ctx(false),
        )
        .unwrap();
        assert!(all.requires_auth("/watch", &app));
        assert!(!all.requires_auth("/login", &app));
        assert!(!all.requires_auth("/expired", &app));
        assert!(!all.requires_auth("/_aether/studio", &app));
    }

    #[test]
    fn invalid_configs_name_the_problem() {
        let e = errs(
            json!({ "verifier": { "type": "session_endpoint", "url": "http://api.example.com" } }),
            false,
        );
        assert!(e.contains("https://"), "{e}");
        // Plain http is fine on the dev server and for localhost.
        assert!(build(
            &json!({ "verifier": { "type": "session_endpoint", "url": "http://localhost:3000/s" } }),
            &ctx(false)
        )
        .is_ok());
        let e = errs(json!({ "verifier": { "type": "static" } }), false);
        assert!(e.contains("development only"), "{e}");
        let e = errs(json!({ "verifier": { "type": "jwt" } }), false);
        assert!(e.contains("not supported yet"), "{e}");
        let e =
            errs(json!({ "verifier": { "type": "trusted_header", "id_header": "x-user" } }), false);
        assert!(e.contains("trust anchor"), "{e}");
        let e = errs(
            json!({ "verifier": { "type": "trusted_header", "id_header": "x-user",
                "proxy_secret": { "header": "x-proxy", "value": "literal-secret-value" } } }),
            false,
        );
        assert!(e.contains("literal secret"), "{e}");
        let e = errs(
            json!({ "verifier": { "type": "session_endpoint", "url": "https://a.example/s" },
                "public_routes": ["/a"], "protected_routes": ["/a"], "requre": "all" }),
            false,
        );
        assert!(e.contains("both"), "{e}");
        assert!(e.contains("unknown key `server.auth.requre`"), "{e}");
        let e = errs(json!({}), false);
        assert!(e.contains("verifier` is required"), "{e}");
    }

    #[tokio::test]
    async fn trusted_header_secret_comes_from_the_environment() {
        std::env::set_var("AETHER_TEST_PROXY_SECRET", "0123456789abcdef-proxy");
        let a = build(
            &json!({ "verifier": { "type": "trusted_header", "id_header": "x-user",
                "proxy_secret": { "header": "x-proxy", "value": { "env": "AETHER_TEST_PROXY_SECRET" } } } }),
            &ctx(false),
        )
        .unwrap();
        let mut h = HeaderMap::new();
        h.insert("x-user", HeaderValue::from_static("u_ada"));
        h.insert("x-proxy", HeaderValue::from_static("0123456789abcdef-proxy"));
        assert_eq!(a.authenticate(&h).await.unwrap().unwrap().account_id, "u_ada");
        let e = errs(
            json!({ "verifier": { "type": "trusted_header", "id_header": "x-user",
                "proxy_secret": { "header": "x-proxy", "value": { "env": "AETHER_TEST_UNSET_VAR" } } } }),
            false,
        );
        assert!(e.contains("is not set"), "{e}");
    }

    #[tokio::test]
    async fn static_verifier_loads_dev_principals_and_maps_unavailable() {
        let dir = std::env::temp_dir().join(format!("aether_auth_dev_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("auth.dev.json"),
            r#"{"principals":[{"id":"u_ada","display_name":"Ada","bearer":"dev-ada",
                "cookie":{"name":"ae_dev","value":"ada"}}]}"#,
        )
        .unwrap();
        let a = build(
            &json!({ "verifier": { "type": "static" } }),
            &BuildContext { dev_mode: true, base_dir: dir.clone() },
        )
        .unwrap();
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, HeaderValue::from_static("Bearer dev-ada"));
        assert_eq!(a.authenticate(&h).await.unwrap().unwrap().display_name, "Ada");
        let mut c = HeaderMap::new();
        c.insert(COOKIE, HeaderValue::from_static("ae_dev=ada"));
        assert_eq!(a.authenticate(&c).await.unwrap().unwrap().account_id, "u_ada");

        // `on_verifier_error: unauthenticated` turns an outage into a 401.
        let down = build(
            &json!({ "verifier": { "type": "session_endpoint", "url": "http://127.0.0.1:9/s",
                "timeout_ms": 50 }, "on_verifier_error": "unauthenticated" }),
            &ctx(true),
        )
        .unwrap();
        assert!(matches!(down.authenticate(&c).await, Err(AuthError::Unauthenticated(_))));
        let _ = std::fs::remove_dir_all(dir);
    }
}
