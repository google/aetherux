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

//! Server-side request authentication (`Authenticator`, `Principal`, `AuthError`)
//! and SSR `sys.auth.*` state seeding (`STATE_SEMANTICS.md` §22).
//!
//! Security Invariant:
//! Only display fields (`id`, `displayName`, `email`, `avatarUrl`) are projected
//! into `sys.auth.{status, account, accounts}` for SSR and client hydration.
//! Bearer tokens, session cookies, and raw server-side claims never enter
//! `sys.auth.*`, `dynamic_state`, or SSR HTML.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, COOKIE, VARY, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::error::{error_codes, ProblemDetails};

mod cache;
pub mod config;
mod routes;
mod verifiers;
pub(crate) use verifiers::constant_time_eq;

pub use config::resolve_authenticator;

/// Display-only account metadata exposed at `sys.auth.account` and
/// `sys.auth.accounts` (`STATE_SEMANTICS.md` §22).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthAccountSummary {
    pub id: String,
    #[serde(rename = "displayName", alias = "display_name")]
    pub display_name: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, rename = "avatarUrl", alias = "avatar_url")]
    pub avatar_url: Option<String>,
}

impl AuthAccountSummary {
    pub fn new(id: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self { id: id.into(), display_name: display_name.into(), email: None, avatar_url: None }
    }

    pub fn with_email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    pub fn with_avatar_url(mut self, avatar_url: impl Into<String>) -> Self {
        self.avatar_url = Some(avatar_url.into());
        self
    }

    /// Converts this account summary into the canonical `{id, displayName, email, avatarUrl}`
    /// JSON object stored under `sys.auth.account` and `sys.auth.accounts`.
    pub fn to_state_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "displayName": self.display_name,
            "email": self.email,
            "avatarUrl": self.avatar_url,
        })
    }
}

/// Authenticated caller identity resolved by an [`Authenticator`].
///
/// Server-side `claims` are available to Rust data providers and handlers but
/// are never serialized into `sys.auth.*` or SSR state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    pub account_id: String,
    pub display_name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub accounts: Vec<AuthAccountSummary>,
    pub claims: BTreeMap<String, serde_json::Value>,
}

impl Principal {
    pub fn new(account_id: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            account_id: account_id.into(),
            display_name: display_name.into(),
            email: None,
            avatar_url: None,
            accounts: Vec::new(),
            claims: BTreeMap::new(),
        }
    }

    pub fn with_email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    pub fn with_avatar_url(mut self, avatar_url: impl Into<String>) -> Self {
        self.avatar_url = Some(avatar_url.into());
        self
    }

    pub fn with_accounts(mut self, accounts: Vec<AuthAccountSummary>) -> Self {
        self.accounts = accounts;
        self
    }

    pub fn with_claim(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.claims.insert(key.into(), value);
        self
    }

    /// Primary display account summary for this principal.
    pub fn primary_account(&self) -> AuthAccountSummary {
        AuthAccountSummary {
            id: self.account_id.clone(),
            display_name: self.display_name.clone(),
            email: self.email.clone(),
            avatar_url: self.avatar_url.clone(),
        }
    }

    /// Full list of accounts known for this session (always includes
    /// [`Self::primary_account`]).
    pub fn all_accounts(&self) -> Vec<AuthAccountSummary> {
        let primary = self.primary_account();
        if self.accounts.is_empty() {
            return vec![primary];
        }
        let mut list = Vec::with_capacity(self.accounts.len() + 1);
        if !self.accounts.iter().any(|a| a.id == primary.id) {
            list.push(primary);
        }
        list.extend(self.accounts.iter().cloned());
        list
    }
}

/// Authentication or authorization failure returned by [`Authenticator::authenticate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// Credentials are missing, expired, or invalid (`401 Unauthorized`).
    Unauthenticated(String),
    /// Caller is authenticated, but not permitted to access the resource (`403 Forbidden`).
    Forbidden(String),
    /// The credential verifier could not answer (outage, timeout, malformed
    /// reply): `503 Service Unavailable` (`server.auth.on_verifier_error`).
    Unavailable(String),
}

impl AuthError {
    pub fn unauthenticated(detail: impl Into<String>) -> Self {
        Self::Unauthenticated(detail.into())
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::Forbidden(detail.into())
    }

    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self::Unavailable(detail.into())
    }

    pub fn detail(&self) -> &str {
        match self {
            Self::Unauthenticated(msg) | Self::Forbidden(msg) | Self::Unavailable(msg) => {
                msg.as_str()
            }
        }
    }
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthenticated(msg) => write!(f, "unauthenticated: {msg}"),
            Self::Forbidden(msg) => write!(f, "forbidden: {msg}"),
            Self::Unavailable(msg) => write!(f, "unavailable: {msg}"),
        }
    }
}

impl std::error::Error for AuthError {}

/// Pluggable request authenticator for the Aether server. Apps configure one in
/// `aether_app_config.json` (`server.auth`, see [`config`]); nothing in the
/// server binary needs editing.
#[async_trait::async_trait]
pub trait Authenticator: Send + Sync {
    /// Inspects incoming request headers and returns:
    /// - `Ok(Some(principal))` when the request carries valid credentials;
    /// - `Ok(None)` when the request is anonymous;
    /// - `Err(AuthError::Unauthenticated(_))` when credentials are invalid or expired;
    /// - `Err(AuthError::Forbidden(_))` when the principal is barred;
    /// - `Err(AuthError::Unavailable(_))` when the verifier could not answer.
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError>;

    /// Whether `route` (canonical stem, with or without leading `/`) requires
    /// an authenticated [`Principal`].
    ///
    /// Defaults to [`AppConfig::route_requires_auth`].
    fn requires_auth(&self, route: &str, app_cfg: &AppConfig) -> bool {
        app_cfg.route_requires_auth(route)
    }

    /// Optional hook allowing the authenticator or host data provider to
    /// supply principal-scoped dynamic state for `route`.
    ///
    /// Merged into the route's initial dynamic state before `sys.auth.*` is
    /// seeded, so `sys.auth.*` remains authoritative.
    fn route_data(
        &self,
        _route: &str,
        _principal: Option<&Principal>,
    ) -> Option<serde_json::Value> {
        None
    }
}

/// Object-safe helper to authenticate a full [`axum::http::Request`] via a
/// trait object (`&dyn Authenticator`).
pub async fn authenticate_request<B>(
    authenticator: &dyn Authenticator,
    request: &axum::http::Request<B>,
) -> Result<Option<Principal>, AuthError> {
    authenticator.authenticate(request.headers()).await
}

/// Authenticates an action or data-provider request and returns either the
/// resolved [`Principal`] (or `None` when anonymous is permitted) or a ready
/// `401`/`403`/`503` RFC 7807 [`Response`].
pub async fn authenticate_action_headers(
    authenticator: Option<&dyn Authenticator>,
    headers: &HeaderMap,
    app_cfg: &AppConfig,
    route_or_endpoint: &str,
) -> Result<Option<Principal>, Response> {
    let Some(auth) = authenticator else {
        return Ok(None);
    };
    match authenticate_for_route(auth, headers, app_cfg, route_or_endpoint).await {
        Ok(seed) => Ok(seed.principal),
        Err(err) => Err(auth_error_response(route_or_endpoint, &err)),
    }
}

#[async_trait::async_trait]
impl<F> Authenticator for F
where
    F: Fn(&HeaderMap) -> Result<Option<Principal>, AuthError> + Send + Sync,
{
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        (self)(headers)
    }
}

/// In-memory [`Authenticator`] supporting Bearer tokens, session cookies, and
/// custom session headers, plus optional per-route auth requirements.
#[derive(Clone, Debug, Default)]
pub struct StaticCredentialsAuthenticator {
    bearer_tokens: BTreeMap<String, Principal>,
    cookies: BTreeMap<(String, String), Principal>,
    cookie_names: BTreeSet<String>,
    custom_headers: BTreeMap<(String, String), Principal>,
    custom_header_names: BTreeSet<String>,
    require_auth_default: Option<bool>,
    protected_routes: BTreeSet<String>,
    public_routes: BTreeSet<String>,
}

impl StaticCredentialsAuthenticator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a valid `Authorization: Bearer <token>` credential mapping to `principal`.
    pub fn with_bearer_token(mut self, token: impl Into<String>, principal: Principal) -> Self {
        self.bearer_tokens.insert(token.into(), principal);
        self
    }

    /// Registers a valid cookie `cookie_name=cookie_value` mapping to `principal`.
    pub fn with_cookie(
        mut self,
        cookie_name: impl Into<String>,
        cookie_value: impl Into<String>,
        principal: Principal,
    ) -> Self {
        let name = cookie_name.into();
        self.cookie_names.insert(name.clone());
        self.cookies.insert((name, cookie_value.into()), principal);
        self
    }

    /// Registers a valid custom header `header_name: header_value` mapping to `principal`.
    pub fn with_header(
        mut self,
        header_name: impl Into<String>,
        header_value: impl Into<String>,
        principal: Principal,
    ) -> Self {
        let name = header_name.into().to_ascii_lowercase();
        self.custom_header_names.insert(name.clone());
        self.custom_headers.insert((name, header_value.into()), principal);
        self
    }

    /// Overrides the default route-auth requirement (when `None`, falls back to
    /// [`AppConfig::route_requires_auth`]).
    pub fn with_require_auth_by_default(mut self, required: bool) -> Self {
        self.require_auth_default = Some(required);
        self
    }

    /// Marks `route` (e.g. `"watch"` or `"/watch"`) as requiring authentication.
    pub fn with_protected_route(mut self, route: impl Into<String>) -> Self {
        let clean = route.into().trim_start_matches('/').to_string();
        self.public_routes.remove(&clean);
        self.protected_routes.insert(clean);
        self
    }

    /// Marks `route` (e.g. `"login"` or `"/login"`) as publicly accessible without credentials.
    pub fn with_public_route(mut self, route: impl Into<String>) -> Self {
        let clean = route.into().trim_start_matches('/').to_string();
        self.protected_routes.remove(&clean);
        self.public_routes.insert(clean);
        self
    }
}

impl StaticCredentialsAuthenticator {
    /// The synchronous lookup behind [`Authenticator::authenticate`].
    pub fn lookup(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        // 1. Check `Authorization: Bearer <token>`.
        if let Some(auth_hdr) = headers.get(AUTHORIZATION) {
            let raw = auth_hdr
                .to_str()
                .map_err(|_| AuthError::unauthenticated("malformed Authorization header"))?
                .trim();
            // The auth-scheme is case-insensitive (RFC 9110 §11.1).
            let token = raw
                .split_once(char::is_whitespace)
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
                .map(|(_, rest)| rest.trim())
                .filter(|t| !t.is_empty())
                .ok_or_else(|| AuthError::unauthenticated("expected Bearer authorization token"))?;
            if let Some(principal) = self.bearer_tokens.get(token) {
                return Ok(Some(principal.clone()));
            }
            return Err(AuthError::unauthenticated("invalid or expired bearer token"));
        }

        // 2. Check registered custom session headers.
        for hdr_name in &self.custom_header_names {
            if let Some(hdr_val) = headers.get(hdr_name.as_str()) {
                let val_str = hdr_val
                    .to_str()
                    .map_err(|_| AuthError::unauthenticated("malformed session header"))?
                    .trim();
                if val_str.is_empty() {
                    continue;
                }
                if let Some(principal) =
                    self.custom_headers.get(&(hdr_name.clone(), val_str.to_string()))
                {
                    return Ok(Some(principal.clone()));
                }
                return Err(AuthError::unauthenticated("invalid session header"));
            }
        }

        // 3. Check registered session cookies in `Cookie`.
        if !self.cookie_names.is_empty() {
            let mut saw_registered_cookie = false;
            for cookie_hdr in headers.get_all(COOKIE).iter().filter_map(|h| h.to_str().ok()) {
                for pair in cookie_hdr.split(';') {
                    let Some((raw_name, raw_val)) = pair.trim().split_once('=') else {
                        continue;
                    };
                    let name = raw_name.trim();
                    let val = raw_val.trim();
                    if !self.cookie_names.contains(name) || val.is_empty() {
                        continue;
                    }
                    saw_registered_cookie = true;
                    if let Some(principal) = self.cookies.get(&(name.to_string(), val.to_string()))
                    {
                        return Ok(Some(principal.clone()));
                    }
                }
            }
            if saw_registered_cookie {
                return Err(AuthError::unauthenticated("invalid or expired session cookie"));
            }
        }

        Ok(None)
    }
}

#[async_trait::async_trait]
impl Authenticator for StaticCredentialsAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        self.lookup(headers)
    }

    fn requires_auth(&self, route: &str, app_cfg: &AppConfig) -> bool {
        let clean = route.trim_start_matches('/');
        if app_cfg.is_auth_exempt_route(clean) {
            return false;
        }
        if self.public_routes.contains(clean) {
            return false;
        }
        if self.protected_routes.contains(clean) {
            return true;
        }
        self.require_auth_default.unwrap_or_else(|| app_cfg.route_requires_auth(clean))
    }
}

/// Resolved per-request authentication state for SSR rendering and ETag salting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthStateSeed {
    pub principal: Option<Principal>,
}

impl AuthStateSeed {
    pub fn from_principal(principal: Option<Principal>) -> Self {
        Self { principal }
    }

    /// `"signed_in"` when a [`Principal`] is present, else `"signed_out"`.
    pub fn status(&self) -> &'static str {
        if self.principal.is_some() {
            "signed_in"
        } else {
            "signed_out"
        }
    }

    /// JSON value for `sys.auth.account` (`{id, displayName, email, avatarUrl}` or `null`).
    pub fn account_json(&self) -> serde_json::Value {
        match &self.principal {
            Some(p) => p.primary_account().to_state_json(),
            None => serde_json::Value::Null,
        }
    }

    /// JSON array for `sys.auth.accounts`.
    pub fn accounts_json(&self) -> serde_json::Value {
        match &self.principal {
            Some(p) => serde_json::Value::Array(
                p.all_accounts().into_iter().map(|a| a.to_state_json()).collect(),
            ),
            None => serde_json::Value::Array(Vec::new()),
        }
    }

    /// Deterministic ETag salt fragment (`"-au0"` when signed out, or
    /// `"-au<base62_hash>"` of the principal's display metadata when signed in)
    /// so cached responses are strictly isolated per principal.
    pub fn etag_salt_fragment(&self) -> String {
        match &self.principal {
            None => "-au0".to_string(),
            Some(p) => {
                let payload = serde_json::json!({
                    "account": p.primary_account().to_state_json(),
                    "accounts": self.accounts_json(),
                });
                let bytes = serde_json::to_vec(&payload).unwrap_or_default();
                format!("-au{}", aether_common::hash62_64(&bytes))
            }
        }
    }
}

/// Authenticates `headers` for `route` using `authenticator` and `app_cfg`.
///
/// Returns `Ok(AuthStateSeed)` when the request is permitted to proceed (either
/// signed in, or anonymous on a public route), or `Err(AuthError)` when the
/// request must be rejected with `401`, `403` or `503`.
///
/// On a route that does not require authentication, invalid credentials (a
/// stale cookie) and an unavailable verifier render the page signed out
/// rather than failing it; only `Forbidden` still rejects.
pub async fn authenticate_for_route(
    authenticator: &dyn Authenticator,
    headers: &HeaderMap,
    app_cfg: &AppConfig,
    route: &str,
) -> Result<AuthStateSeed, AuthError> {
    let requires_auth = authenticator.requires_auth(route, app_cfg);
    match authenticator.authenticate(headers).await {
        Ok(Some(principal)) => Ok(AuthStateSeed::from_principal(Some(principal))),
        Ok(None) => {
            if requires_auth {
                Err(AuthError::unauthenticated(format!(
                    "authentication required for route '/{}'",
                    route.trim_start_matches('/')
                )))
            } else {
                Ok(AuthStateSeed::from_principal(None))
            }
        }
        Err(AuthError::Unauthenticated(_) | AuthError::Unavailable(_)) if !requires_auth => {
            Ok(AuthStateSeed::from_principal(None))
        }
        Err(err) => Err(err),
    }
}

/// The RFC 7807 response for a rejected request: `401`, `403` or `503`.
pub fn auth_error_response(route: &str, err: &AuthError) -> Response {
    match err {
        AuthError::Unauthenticated(detail) => unauthenticated_response(route, detail),
        AuthError::Forbidden(detail) => forbidden_response(route, detail),
        AuthError::Unavailable(detail) => unavailable_response(route, detail),
    }
}

/// Seeds `sys.auth.{status, account, accounts}` (both flat keys and nested under
/// `sys.auth`) into `state_json` for SSR and client hydration.
pub fn inject_auth_into_state_json(state_json: &mut serde_json::Value, seed: &AuthStateSeed) {
    if !state_json.is_object() {
        *state_json = serde_json::json!({});
    }
    let Some(obj) = state_json.as_object_mut() else {
        return;
    };
    let status_val = serde_json::Value::String(seed.status().to_string());
    let account_val = seed.account_json();
    let accounts_val = seed.accounts_json();

    obj.insert("sys.auth.status".to_string(), status_val.clone());
    obj.insert("sys.auth.account".to_string(), account_val.clone());
    obj.insert("sys.auth.accounts".to_string(), accounts_val.clone());

    let mut sys_map = obj.get("sys").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    sys_map.insert(
        "auth".to_string(),
        serde_json::json!({
            "status": status_val,
            "account": account_val,
            "accounts": accounts_val,
        }),
    );
    obj.insert("sys".to_string(), serde_json::Value::Object(sys_map));
}

/// Appends `Vary: Authorization, Cookie` to `headers` when not already present.
pub fn insert_auth_vary_headers(headers: &mut HeaderMap) {
    let existing: String = headers
        .get_all(VARY)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ")
        .to_ascii_lowercase();
    if !existing.split(',').any(|p| p.trim() == "authorization") {
        headers.append(VARY, HeaderValue::from_static("Authorization"));
    }
    if !existing.split(',').any(|p| p.trim() == "cookie") {
        headers.append(VARY, HeaderValue::from_static("Cookie"));
    }
}

/// Marks a response rendered for an authenticated request as private (never
/// stored by shared caches), or `no-store` for an unauthenticated `errors.401`
/// fallback page. Anonymous responses keep their existing `Cache-Control`.
pub fn apply_auth_cache_control(
    headers: &mut HeaderMap,
    seed: &AuthStateSeed,
    is_auth_error_fallback: bool,
) {
    if is_auth_error_fallback {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return;
    }
    if seed.principal.is_none() {
        return;
    }
    let existing = headers.get(CACHE_CONTROL).and_then(|v| v.to_str().ok()).unwrap_or("");
    if existing.split(',').any(|d| matches!(d.trim(), "private" | "no-store")) {
        return;
    }
    let merged = if existing.trim().is_empty() {
        "private, no-cache".to_string()
    } else {
        format!("private, {existing}")
    };
    if let Ok(val) = HeaderValue::from_str(&merged) {
        headers.insert(CACHE_CONTROL, val);
    }
}

/// Builds a standard `401 Unauthorized` RFC 7807 `ProblemDetails` response.
pub fn unauthenticated_response(route: &str, detail: &str) -> Response {
    let instance = format!("/{}", route.trim_start_matches('/'));
    let problem = ProblemDetails::new(
        StatusCode::UNAUTHORIZED,
        error_codes::ERR_SDUI_UNAUTHENTICATED,
        "Unauthenticated",
        if detail.is_empty() { "Authentication required" } else { detail },
    )
    .with_instance(instance);
    let mut resp = problem.into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hdrs.insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    insert_auth_vary_headers(hdrs);
    resp
}

/// Builds a `503 Service Unavailable` RFC 7807 `ProblemDetails` response for an
/// unavailable credential verifier. The detail is generic: verifier errors can
/// name internal hosts.
pub fn unavailable_response(route: &str, _detail: &str) -> Response {
    let instance = format!("/{}", route.trim_start_matches('/'));
    let problem = ProblemDetails::new(
        StatusCode::SERVICE_UNAVAILABLE,
        error_codes::ERR_SDUI_AUTH_UNAVAILABLE,
        "Authentication Unavailable",
        "The sign-in service is temporarily unavailable. Try again shortly.",
    )
    .with_instance(instance);
    let mut resp = problem.into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hdrs.insert(axum::http::header::RETRY_AFTER, HeaderValue::from_static("5"));
    insert_auth_vary_headers(hdrs);
    resp
}

/// Builds a standard `403 Forbidden` RFC 7807 `ProblemDetails` response.
pub fn forbidden_response(route: &str, detail: &str) -> Response {
    let instance = format!("/{}", route.trim_start_matches('/'));
    let problem = ProblemDetails::new(
        StatusCode::FORBIDDEN,
        error_codes::ERR_SDUI_FORBIDDEN,
        "Forbidden",
        if detail.is_empty() { "Access denied" } else { detail },
    )
    .with_instance(instance);
    let mut resp = problem.into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    insert_auth_vary_headers(hdrs);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn principal_projects_display_fields_only_and_never_leaks_claims_or_tokens() {
        let secret_token = "test_oauth_SECRET_ACCESS_TOKEN_DO_NOT_LEAK";
        let secret_refresh = "1//0gSECRET_REFRESH_TOKEN_DO_NOT_LEAK";
        let principal = Principal::new("acct_42", "Ada Lovelace")
            .with_email("ada@example.com")
            .with_avatar_url("https://example.com/ada.png")
            .with_claim("raw_access_token", serde_json::json!(secret_token))
            .with_claim("raw_refresh_token", serde_json::json!(secret_refresh))
            .with_claim("internal_roles", serde_json::json!(["admin", "billing"]));

        let seed = AuthStateSeed::from_principal(Some(principal));
        let mut state_json = serde_json::json!({"greeting": "Hello"});
        inject_auth_into_state_json(&mut state_json, &seed);

        assert_eq!(state_json["sys.auth.status"], "signed_in");
        assert_eq!(state_json["sys.auth.account"]["id"], "acct_42");
        assert_eq!(state_json["sys.auth.account"]["displayName"], "Ada Lovelace");
        assert_eq!(state_json["sys.auth.account"]["email"], "ada@example.com");
        assert_eq!(state_json["sys.auth.account"]["avatarUrl"], "https://example.com/ada.png");
        assert_eq!(state_json["sys.auth.accounts"].as_array().unwrap().len(), 1);
        assert_eq!(state_json["sys"]["auth"]["status"], "signed_in");
        assert_eq!(state_json["sys"]["auth"]["account"]["id"], "acct_42");

        let serialized = serde_json::to_string(&state_json).unwrap();
        assert!(!serialized.contains(secret_token), "access token leaked into state JSON");
        assert!(!serialized.contains(secret_refresh), "refresh token leaked into state JSON");
        assert!(
            !serialized.contains("raw_access_token"),
            "server claim key leaked into state JSON"
        );
        assert!(!serialized.contains("internal_roles"), "server claim key leaked into state JSON");
    }

    #[tokio::test]
    async fn static_credentials_authenticator_validates_bearer_and_cookie_and_enforces_routes() {
        let ada = Principal::new("u_ada", "Ada").with_email("ada@example.com");
        let grace = Principal::new("u_grace", "Grace").with_email("grace@example.com");
        let auth = StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok_ada_secret", ada.clone())
            .with_cookie("ae_sid", "sid_grace_secret", grace.clone())
            .with_require_auth_by_default(true)
            .with_public_route("/public");

        let app_cfg = AppConfig::default();

        // 1. Valid bearer token -> signed in as Ada.
        let mut h_bearer = HeaderMap::new();
        h_bearer.insert(AUTHORIZATION, HeaderValue::from_static("Bearer tok_ada_secret"));
        let seed = authenticate_for_route(&auth, &h_bearer, &app_cfg, "watch").await.unwrap();
        assert_eq!(seed.status(), "signed_in");
        assert_eq!(seed.principal.as_ref().unwrap().account_id, "u_ada");

        // 2. Valid session cookie -> signed in as Grace.
        let mut h_cookie = HeaderMap::new();
        h_cookie.insert(COOKIE, HeaderValue::from_static("theme=dark; ae_sid=sid_grace_secret"));
        let seed = authenticate_for_route(&auth, &h_cookie, &app_cfg, "watch").await.unwrap();
        assert_eq!(seed.status(), "signed_in");
        assert_eq!(seed.principal.as_ref().unwrap().account_id, "u_grace");

        // 3. Invalid bearer token -> Unauthenticated error.
        let mut h_bad = HeaderMap::new();
        h_bad.insert(AUTHORIZATION, HeaderValue::from_static("Bearer wrong_token"));
        assert!(matches!(
            authenticate_for_route(&auth, &h_bad, &app_cfg, "watch").await,
            Err(AuthError::Unauthenticated(_))
        ));

        // 4. Anonymous request on protected route -> Unauthenticated error.
        let h_empty = HeaderMap::new();
        assert!(matches!(
            authenticate_for_route(&auth, &h_empty, &app_cfg, "watch").await,
            Err(AuthError::Unauthenticated(_))
        ));

        // 5. Anonymous request on public route -> SignedOut seed.
        let seed_pub = authenticate_for_route(&auth, &h_empty, &app_cfg, "public").await.unwrap();
        assert_eq!(seed_pub.status(), "signed_out");
        assert!(seed_pub.principal.is_none());

        // 6. A stale credential on a public route renders it signed out.
        let seed_stale = authenticate_for_route(&auth, &h_bad, &app_cfg, "public").await.unwrap();
        assert_eq!(seed_stale.status(), "signed_out");

        // 7. The login route is always public.
        assert!(!auth.requires_auth("/login", &app_cfg));
    }

    #[tokio::test]
    async fn bearer_scheme_is_case_insensitive_and_signed_in_pages_are_private() {
        let auth = StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok", Principal::new("u_ada", "Ada"));
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, HeaderValue::from_static("BEARER   tok"));
        assert_eq!(auth.authenticate(&h).await.unwrap().unwrap().account_id, "u_ada");
        h.insert(AUTHORIZATION, HeaderValue::from_static("Basic tok"));
        assert!(auth.authenticate(&h).await.is_err());

        let signed_in = AuthStateSeed::from_principal(Some(Principal::new("u_ada", "Ada")));
        let mut hdrs = HeaderMap::new();
        hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        apply_auth_cache_control(&mut hdrs, &signed_in, false);
        assert_eq!(hdrs[CACHE_CONTROL], "private, no-cache");
        apply_auth_cache_control(&mut hdrs, &signed_in, false);
        assert_eq!(hdrs[CACHE_CONTROL], "private, no-cache");

        let mut anon = HeaderMap::new();
        anon.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        apply_auth_cache_control(&mut anon, &AuthStateSeed::from_principal(None), false);
        assert_eq!(anon[CACHE_CONTROL], "no-cache");
        apply_auth_cache_control(&mut anon, &AuthStateSeed::from_principal(None), true);
        assert_eq!(anon[CACHE_CONTROL], "no-store");
    }

    #[test]
    fn etag_salt_differs_across_principals_and_signed_out() {
        let seed_anon = AuthStateSeed::from_principal(None);
        let seed_ada = AuthStateSeed::from_principal(Some(Principal::new("u_ada", "Ada")));
        let seed_bob = AuthStateSeed::from_principal(Some(Principal::new("u_bob", "Bob")));

        assert_eq!(seed_anon.etag_salt_fragment(), "-au0");
        assert_ne!(seed_ada.etag_salt_fragment(), seed_anon.etag_salt_fragment());
        assert_ne!(seed_ada.etag_salt_fragment(), seed_bob.etag_salt_fragment());
        assert_eq!(
            seed_ada.etag_salt_fragment(),
            AuthStateSeed::from_principal(Some(Principal::new("u_ada", "Ada")))
                .etag_salt_fragment()
        );
    }
}
