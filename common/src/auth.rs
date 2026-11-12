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

//! Which requests carry the user's credentials: the top-level `auth` section of
//! `aether_app_config.json`, and the attachment rule every client applies
//! (`conformance/STATE_SEMANTICS.md` §22, rule 1).
//!
//! ```json
//! "auth": { "mode": "bearer", "origins": ["https://api.example.com"] }
//! ```
//!
//! - `mode` (`"none"` | `"cookie"` | `"bearer"` | `"session"`) is the app default. It applies to
//!   the app's own route, layout, lazy-view and resource requests, and to server actions whose
//!   `endpoints` rule names no `auth`. `"auth": "bearer"` is shorthand for `{ "mode": "bearer" }`;
//!   `true` (or `{ "enabled": true }`) means `"session"`, where the registered `CredentialProvider`
//!   decides the headers, and `false` means `"none"`.
//! - `origins` lists origins besides the app's own that may receive credentials. Every
//!   `endpoints.routes` `origin` whose resolved `auth` is enabled is added automatically.
//!
//! A request gets credentials only when all of these hold:
//! 1. it is an Aether request (a server action, route, layout, lazy view or resource), not an
//!    image, a script `fetch`, or anything else;
//! 2. its mode is enabled: `ServerActionParams.auth` for server actions (which the compilers
//!    resolve from `endpoints`, falling back to the app default), the app default otherwise;
//! 3. it comes from a trusted route;
//! 4. its URL is a path on the app's own server, or its origin is the app's origin or one of the
//!    auth origins.
//!
//! This module decides only *whether* and *which kind*. Tokens themselves never leave the
//! client's `CredentialProvider`: they are not in state, CEL, scripts, logs or `$event`.
//!
//! This module has no protobuf dependency; callers map [`EndpointAuth`] to the
//! `EndpointAuth` proto enum.

use serde_json::Value;

use crate::app_policy::Origin;
use crate::endpoints::{EndpointAuth, EndpointsConfig};

/// What a request is for, as far as credentials are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthRequestKind {
    /// A `SERVER_ACTION` command.
    ServerAction,
    /// A route (navigation) request to the app's server.
    Route,
    /// A layout or component (`X-Aether-LFHs`) request.
    Layout,
    /// A lazy view request.
    LazyView,
    /// A `FETCH_RESOURCE` request.
    Resource,
    /// A push notification register or unregister request (`STATE_SEMANTICS.md` §25).
    Notifications,
    /// An image, font or other media fetch. Never gets credentials.
    Media,
    /// `http.fetch` from a script. Never gets credentials.
    ScriptFetch,
}

impl AuthRequestKind {
    /// Parses the snake_case name used by the conformance corpus.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "server_action" => Self::ServerAction,
            "route" => Self::Route,
            "layout" => Self::Layout,
            "lazy_view" => Self::LazyView,
            "resource" => Self::Resource,
            "notifications" => Self::Notifications,
            "media" => Self::Media,
            "script_fetch" => Self::ScriptFetch,
            _ => return None,
        })
    }
}

/// One request a client is about to send.
#[derive(Clone, Copy, Debug)]
pub struct AuthRequest<'a> {
    pub kind: AuthRequestKind,
    /// The URL as sent: an absolute `http(s)://` URL, or a `/` path on the app's server.
    pub url: &'a str,
    /// The app's own server origin (`scheme://host[:port]`); may be empty when `url` is a path.
    pub app_origin: &'a str,
    /// `ServerActionParams.auth` for server actions; ignored for every other kind.
    pub endpoint_auth: EndpointAuth,
    /// Whether the route that issued the request is trusted.
    pub trusted: bool,
}

/// The app's credential policy: the top-level `auth` section plus the endpoint origins that
/// enable `auth`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthPolicy {
    /// The app default (`auth.mode`).
    pub mode: EndpointAuth,
    /// Origins besides the app's own that may receive credentials, lowercased, sorted and
    /// deduplicated.
    pub origins: Vec<String>,
}

impl AuthPolicy {
    /// Reads and validates the policy from a parsed `aether_app_config.json`. A missing `auth`
    /// key is the closed default: no credentials anywhere.
    pub fn from_app_config(config: &Value) -> Result<AuthPolicy, String> {
        let AppAuth { mode, mut origins } = parse_app_auth(config)?;
        let endpoints = EndpointsConfig::from_app_config(config).map_err(|e| e.to_string())?;
        origins.extend(endpoints.auth_origins());
        if mode.is_enabled() {
            let notifications = crate::notifications::NotificationsPolicy::from_app_config(config)?;
            origins.extend(notifications.auth_origins());
        }
        origins.sort();
        origins.dedup();
        Ok(AuthPolicy { mode, origins })
    }

    /// The policy of a parsed `aether_app_config.json` as the JSON tag full web pages carry
    /// (`__AE_AUTH__`): `{"mode":"bearer","origins":[..]}`. `None` when the app enables
    /// credentials nowhere (no `auth` mode, no auth origin, no endpoint `auth`), or its `auth`
    /// is malformed (which the bundler reports); the web runtime then attaches none.
    pub fn page_json_for_app_config(config: &Value) -> Option<String> {
        let policy = Self::from_app_config(config).ok()?;
        let endpoints_use_auth =
            EndpointsConfig::from_app_config(config).is_ok_and(|e| e.uses_auth());
        if !policy.is_enabled() && !endpoints_use_auth {
            return None;
        }
        let json = serde_json::json!({
            "mode": policy.mode.as_str(),
            "origins": policy.origins,
            "login_route": unauthenticated_route_for_app_config(config),
        });
        Some(json.to_string())
    }

    /// Whether the policy enables credentials anywhere.
    pub fn is_enabled(&self) -> bool {
        self.mode.is_enabled() || !self.origins.is_empty()
    }

    /// Which credentials `request` carries ([`EndpointAuth::None`] for none).
    pub fn attachment(&self, request: &AuthRequest<'_>) -> EndpointAuth {
        let mode = match request.kind {
            AuthRequestKind::ServerAction => request.endpoint_auth,
            AuthRequestKind::Route
            | AuthRequestKind::Layout
            | AuthRequestKind::LazyView
            | AuthRequestKind::Resource
            | AuthRequestKind::Notifications => self.mode,
            AuthRequestKind::Media | AuthRequestKind::ScriptFetch => return EndpointAuth::None,
        };
        if !mode.is_enabled() || !request.trusted {
            return EndpointAuth::None;
        }
        if self.origin_allowed(request.url, request.app_origin) {
            mode
        } else {
            EndpointAuth::None
        }
    }

    /// Whether `url` is on the app's own server or on an auth origin.
    fn origin_allowed(&self, url: &str, app_origin: &str) -> bool {
        let url = url.trim();
        // A path (but not a protocol-relative `//host` URL) is on the app's own server.
        if url.starts_with('/') && !url.starts_with("//") {
            return true;
        }
        let Some(origin) = Origin::parse(url) else { return false };
        if Origin::parse(app_origin).is_some_and(|app| app == origin) {
            return true;
        }
        self.origins.iter().any(|o| Origin::parse(o).is_some_and(|allowed| allowed == origin))
    }
}

/// The top-level `auth` section, before the endpoint origins are added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AppAuth {
    pub(crate) mode: EndpointAuth,
    pub(crate) origins: Vec<String>,
}

/// The app's sign-in screen by convention: `src/login.tsx` (or `src/login.kt`).
pub const DEFAULT_LOGIN_ROUTE: &str = "/login";

/// Checks an `auth.login_route` value: an app route path such as `"/signin"`.
pub fn validate_login_route(raw: &Value) -> Result<String, String> {
    let route = raw.as_str().map(str::trim).unwrap_or("");
    let ok = route.starts_with('/')
        && route.len() > 1
        && !route.starts_with("//")
        && !route.contains(['?', '#', ' ', '\\'])
        && !route.contains("://");
    if ok {
        Ok(route.to_string())
    } else {
        Err(format!("`auth.login_route` must be an app route path such as \"/signin\" (got {raw})"))
    }
}

/// The sign-in route an `auth` section names (`auth.login_route`), else
/// [`DEFAULT_LOGIN_ROUTE`]. A malformed value falls back to the default (the
/// bundler reports it).
pub fn login_route_from_auth_section(auth: Option<&Value>) -> String {
    auth.and_then(|a| a.get("login_route"))
        .and_then(|r| validate_login_route(r).ok())
        .unwrap_or_else(|| DEFAULT_LOGIN_ROUTE.to_string())
}

/// Where an unauthenticated route request goes first (§22 rule 3), as the web
/// runtime's policy carries it: `errors.401` when set, else the login route.
pub fn unauthenticated_route_for_app_config(config: &Value) -> String {
    config
        .get("errors")
        .and_then(|e| e.get("401"))
        .and_then(|r| r.as_str())
        .map(str::trim)
        .filter(|r| r.starts_with('/'))
        .map(str::to_string)
        .unwrap_or_else(|| login_route_from_auth_section(config.get("auth")))
}

/// Parses the optional top-level `auth` key: `"none" | "cookie" | "bearer" | "session"`, a
/// boolean, or an object with `mode` or `enabled` and optional `origins`.
pub(crate) fn parse_app_auth(config: &Value) -> Result<AppAuth, String> {
    let invalid = || {
        "`auth` must be \"none\", \"cookie\", \"bearer\", \"session\", a boolean, or an object \
         with `mode`"
            .to_string()
    };
    let parse_mode = |s: &str| EndpointAuth::parse(s.trim()).ok_or_else(invalid);
    let from_bool = |b: bool| if b { EndpointAuth::Session } else { EndpointAuth::None };
    match config.get("auth") {
        None | Some(Value::Null) => Ok(AppAuth::default()),
        Some(Value::Bool(b)) => Ok(AppAuth { mode: from_bool(*b), origins: Vec::new() }),
        Some(Value::String(s)) => Ok(AppAuth { mode: parse_mode(s)?, origins: Vec::new() }),
        Some(Value::Object(obj)) => {
            let oidc = parse_oidc_config(obj.get("oidc"))?;
            let mode = if let Some(mode) = obj.get("mode") {
                parse_mode(mode.as_str().ok_or_else(invalid)?)?
            } else if let Some(enabled) = obj.get("enabled") {
                from_bool(enabled.as_bool().ok_or_else(invalid)?)
            } else if oidc.is_some() {
                EndpointAuth::Bearer
            } else if obj.contains_key("login_route") {
                // `{"login_route": "/signin"}` alone names the sign-in screen
                // and enables no credentials.
                EndpointAuth::None
            } else {
                return Err(invalid());
            };
            if let Some(raw) = obj.get("login_route") {
                validate_login_route(raw)?;
            }
            let mut origins = Vec::new();
            match obj.get("origins") {
                None | Some(Value::Null) => {}
                Some(Value::Array(items)) => {
                    for item in items {
                        let origin = item
                            .as_str()
                            .filter(|o| crate::endpoints::is_valid_origin(o.trim()))
                            .ok_or_else(|| {
                                format!(
                                    "`auth.origins` entry {item} must be an origin such as \
                                     \"https://api.example.com\" (`https://host[:port]`, or \
                                     `http://localhost[:port]`, with no path)"
                                )
                            })?;
                        origins.push(normalize_origin(origin));
                    }
                }
                Some(_) => return Err("`auth.origins` must be a list of origins".to_string()),
            }
            Ok(AppAuth { mode, origins })
        }
        Some(_) => Err(invalid()),
    }
}

/// Optional OIDC / OAuth 2.0 + PKCE configuration (`auth.oidc.{issuer, client_id, scopes,
/// redirect_uri}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcConfig {
    /// The OIDC issuer base URL (e.g. `"https://accounts.example.com"`), trimmed without a trailing `/`.
    pub issuer: String,
    /// The OAuth 2.0 client identifier.
    pub client_id: String,
    /// Requested scopes (defaults to `["openid", "profile", "email"]` when omitted).
    pub scopes: Vec<String>,
    /// Redirect URI registered for the authorization code + PKCE callback.
    pub redirect_uri: String,
}

impl OidcConfig {
    /// Parses `auth.oidc` from a parsed `aether_app_config.json`, or returns `Ok(None)` when
    /// `auth.oidc` is absent.
    pub fn from_app_config(config: &Value) -> Result<Option<Self>, String> {
        let Some(Value::Object(auth_obj)) = config.get("auth") else {
            return Ok(None);
        };
        parse_oidc_config(auth_obj.get("oidc"))
    }

    /// Builds an OAuth 2.0 Authorization Code + PKCE (`S256`) authorization request URL against
    /// `{issuer}/authorize`.
    pub fn authorization_url(
        &self,
        code_verifier: &str,
        state: &str,
        login_hint: Option<&str>,
    ) -> String {
        let challenge = pkce_code_challenge_s256(code_verifier);
        let scope = self.scopes.join(" ");
        let mut url = format!(
            "{}/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
            self.issuer.trim_end_matches('/'),
            url_encode_component(&self.client_id),
            url_encode_component(&self.redirect_uri),
            url_encode_component(&scope),
            url_encode_component(&challenge),
            url_encode_component(state),
        );
        if let Some(hint) = login_hint.map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("&login_hint=");
            url.push_str(&url_encode_component(hint));
        }
        url
    }
}

fn parse_oidc_config(val: Option<&Value>) -> Result<Option<OidcConfig>, String> {
    let Some(val) = val else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let obj = val.as_object().ok_or_else(|| {
        "`auth.oidc` must be an object with `issuer`, `client_id`, and `redirect_uri`".to_string()
    })?;
    let issuer = obj
        .get("issuer")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://localhost"))
        .ok_or_else(|| {
            "`auth.oidc.issuer` must be an `https://` URL (or `http://localhost` for dev)"
                .to_string()
        })?
        .trim_end_matches('/')
        .to_string();
    let client_id = obj
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`auth.oidc.client_id` must be a non-empty string".to_string())?
        .to_string();
    let redirect_uri = obj
        .get("redirect_uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`auth.oidc.redirect_uri` must be a non-empty string".to_string())?
        .to_string();
    let scopes = match obj.get("scopes") {
        None | Some(Value::Null) => {
            vec!["openid".to_string(), "profile".to_string(), "email".to_string()]
        }
        Some(Value::Array(items)) => {
            let mut list = Vec::with_capacity(items.len());
            for item in items {
                let s =
                    item.as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| {
                        "`auth.oidc.scopes` entries must be non-empty strings".to_string()
                    })?;
                list.push(s.to_string());
            }
            if list.is_empty() {
                return Err("`auth.oidc.scopes` must not be empty".to_string());
            }
            list
        }
        Some(_) => return Err("`auth.oidc.scopes` must be a list of strings".to_string()),
    };
    Ok(Some(OidcConfig { issuer, client_id, scopes, redirect_uri }))
}

/// Computes the RFC 7636 PKCE `S256` code challenge (`BASE64URL-ENCODE(SHA256(ASCII(verifier)))`,
/// without `=` padding).
pub fn pkce_code_challenge_s256(code_verifier: &str) -> String {
    let digest = sha256_bytes(code_verifier.as_bytes());
    base64url_encode_nopad(&digest)
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0').to_ascii_uppercase());
            out.push(char::from_digit((b & 0x0f) as u32, 16).unwrap_or('0').to_ascii_uppercase());
        }
    }
    out
}

fn base64url_encode_nopad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
    }
    out
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity((data.len() + 9).next_multiple_of(64));
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() + 8) % 64 != 0 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// `origin` trimmed, lowercased, without a trailing `/`.
pub(crate) fn normalize_origin(origin: &str) -> String {
    let origin = origin.trim();
    origin.strip_suffix('/').unwrap_or(origin).to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn policy(config: Value) -> AuthPolicy {
        AuthPolicy::from_app_config(&config).expect("valid config")
    }

    fn request<'a>(kind: AuthRequestKind, url: &'a str) -> AuthRequest<'a> {
        AuthRequest {
            kind,
            url,
            app_origin: "https://app.example.com",
            endpoint_auth: EndpointAuth::Bearer,
            trusted: true,
        }
    }

    #[test]
    fn no_auth_section_attaches_nothing() {
        let p = policy(json!({}));
        assert_eq!(p, AuthPolicy::default());
        assert!(!p.is_enabled());
        assert_eq!(p.attachment(&request(AuthRequestKind::Route, "/")), EndpointAuth::None);
        // A server action still follows its own `auth`: the compilers resolved it.
        assert_eq!(
            p.attachment(&request(AuthRequestKind::ServerAction, "/api/like")),
            EndpointAuth::Bearer
        );
    }

    #[test]
    fn shorthand_forms() {
        assert_eq!(policy(json!({ "auth": "cookie" })).mode, EndpointAuth::Cookie);
        assert_eq!(policy(json!({ "auth": true })).mode, EndpointAuth::Session);
        assert_eq!(policy(json!({ "auth": false })).mode, EndpointAuth::None);
        assert_eq!(policy(json!({ "auth": { "enabled": true } })).mode, EndpointAuth::Session);
        assert_eq!(policy(json!({ "auth": { "mode": "bearer" } })).mode, EndpointAuth::Bearer);
    }

    #[test]
    fn endpoint_origins_with_auth_join_the_explicit_origins() {
        let p = policy(json!({
            "auth": { "mode": "bearer", "origins": ["https://API.example.com/"] },
            "endpoints": { "routes": {
                "/orders/*": { "origin": "https://orders.example.com" },
                "/public/*": { "origin": "https://cdn.example.com", "auth": "none" },
                "/billing/*": { "origin": "https://billing.example.com", "auth": "session" }
            } }
        }));
        assert_eq!(
            p.origins,
            [
                "https://api.example.com",
                "https://billing.example.com",
                "https://orders.example.com"
            ]
        );
    }

    #[test]
    fn foreign_origins_untrusted_routes_and_media_never_get_credentials() {
        let p = policy(json!({ "auth": "bearer" }));
        let mut r = request(AuthRequestKind::Route, "https://evil.example/");
        assert_eq!(p.attachment(&r), EndpointAuth::None);
        r.url = "//evil.example/x";
        assert_eq!(p.attachment(&r), EndpointAuth::None);
        r.url = "https://app.example.com:443/home";
        assert_eq!(p.attachment(&r), EndpointAuth::Bearer);
        r.trusted = false;
        assert_eq!(p.attachment(&r), EndpointAuth::None);
        for kind in [AuthRequestKind::Media, AuthRequestKind::ScriptFetch] {
            assert_eq!(p.attachment(&request(kind, "/img.png")), EndpointAuth::None);
        }
    }

    #[test]
    fn page_json_only_for_apps_that_use_credentials() {
        assert_eq!(AuthPolicy::page_json_for_app_config(&json!({})), None);
        let parsed = |cfg: Value| -> Option<Value> {
            AuthPolicy::page_json_for_app_config(&cfg).map(|s| serde_json::from_str(&s).unwrap())
        };
        assert_eq!(
            parsed(json!({ "auth": "bearer" })),
            Some(json!({ "mode": "bearer", "origins": [], "login_route": "/login" }))
        );
        // An endpoint `auth` alone: the app default stays `none`, actions still attach.
        assert_eq!(
            parsed(json!({ "endpoints": { "routes": { "/api/*": { "auth": "session" } } } })),
            Some(json!({ "mode": "none", "origins": [], "login_route": "/login" }))
        );
        assert_eq!(AuthPolicy::page_json_for_app_config(&json!({ "auth": "oauth" })), None);
    }

    #[test]
    fn login_route_is_conventional_configurable_and_follows_errors_401() {
        assert_eq!(login_route_from_auth_section(None), "/login");
        let cfg = json!({ "auth": { "mode": "cookie", "login_route": "/signin" } });
        assert_eq!(login_route_from_auth_section(cfg.get("auth")), "/signin");
        assert_eq!(unauthenticated_route_for_app_config(&cfg), "/signin");
        let with_401 = json!({ "auth": "cookie", "errors": { "401": "/expired" } });
        assert_eq!(unauthenticated_route_for_app_config(&with_401), "/expired");
        // `{"login_route": ..}` alone is valid and enables no credentials.
        let only = json!({ "auth": { "login_route": "/enter" } });
        assert_eq!(AuthPolicy::from_app_config(&only).unwrap().mode, EndpointAuth::None);
        for bad in ["signin", "//evil.example", "/a?b", "https://x/y", "/"] {
            let cfg = json!({ "auth": { "mode": "cookie", "login_route": bad } });
            let err = AuthPolicy::from_app_config(&cfg).unwrap_err();
            assert!(err.contains("auth.login_route"), "{bad}: {err}");
            assert_eq!(login_route_from_auth_section(cfg.get("auth")), "/login");
        }
    }

    #[test]
    fn malformed_values_name_the_key() {
        for config in [
            json!({ "auth": "oauth" }),
            json!({ "auth": 3 }),
            json!({ "auth": {} }),
            json!({ "auth": { "mode": "bearer", "origins": "https://a.example" } }),
            json!({ "auth": { "mode": "bearer", "origins": ["https://a.example/path"] } }),
            json!({ "auth": { "mode": "bearer", "origins": ["http://a.example"] } }),
        ] {
            let err = AuthPolicy::from_app_config(&config).unwrap_err();
            assert!(err.contains("auth"), "{config}: {err}");
        }
    }

    /// Runs `conformance/testdata/auth_attachment_corpus.json`, which the web runtime's port of
    /// this rule runs too.
    #[test]
    fn conformance_corpus() {
        const CORPUS: &str = include_str!(env!("AUTH_ATTACHMENT_CORPUS_JSON"));
        let corpus: Value = serde_json::from_str(CORPUS).expect("corpus parses");
        let cases = corpus["cases"].as_array().expect("cases array");
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().expect("case name");
            let parsed = AuthPolicy::from_app_config(&case["config"]);
            if let Some(key) = case.get("expect_error").and_then(Value::as_str) {
                let err = parsed.expect_err(name);
                assert!(err.contains(key), "{name}: {err}");
                continue;
            }
            let p = parsed.unwrap_or_else(|e| panic!("{name}: {e}"));
            if let Some(expect) = case.get("expect_policy") {
                let got = json!({ "mode": p.mode.as_str(), "origins": p.origins });
                assert_eq!(&got, expect, "{name}: policy");
            }
            let app_origin = case["app_origin"].as_str().unwrap_or("");
            for check in case["checks"].as_array().expect("checks array") {
                let kind = check["kind"].as_str().and_then(AuthRequestKind::parse).expect("kind");
                let url = check["url"].as_str().expect("url");
                let endpoint_auth = check
                    .get("endpoint_auth")
                    .and_then(Value::as_str)
                    .map_or(EndpointAuth::None, |a| EndpointAuth::parse(a).expect("endpoint_auth"));
                let trusted = check.get("trusted").and_then(Value::as_bool).unwrap_or(true);
                let got =
                    p.attachment(&AuthRequest { kind, url, app_origin, endpoint_auth, trusted });
                assert_eq!(
                    got.as_str(),
                    check["expect"].as_str().expect("expect"),
                    "{name}: {check}"
                );
            }
        }
    }

    #[test]
    fn pkce_s256_matches_rfc7636_test_vector() {
        // RFC 7636 Appendix B test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_code_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn oidc_config_parses_and_builds_authorization_url() {
        let cfg = json!({
            "auth": {
                "oidc": {
                    "issuer": "https://accounts.example.com/",
                    "client_id": "aether-client",
                    "scopes": ["openid", "profile", "email"],
                    "redirect_uri": "https://app.example.com/auth/callback"
                }
            }
        });
        let p = AuthPolicy::from_app_config(&cfg).expect("oidc policy valid");
        assert_eq!(p.mode, EndpointAuth::Bearer);

        let oidc = OidcConfig::from_app_config(&cfg).expect("oidc parses").expect("oidc present");
        assert_eq!(oidc.issuer, "https://accounts.example.com");
        assert_eq!(oidc.client_id, "aether-client");
        assert_eq!(oidc.scopes, vec!["openid", "profile", "email"]);
        assert_eq!(oidc.redirect_uri, "https://app.example.com/auth/callback");

        let url = oidc.authorization_url(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            "state-123",
            Some("alice@example.com"),
        );
        assert_eq!(
            url,
            "https://accounts.example.com/authorize?response_type=code&client_id=aether-client&redirect_uri=https%3A%2F%2Fapp.example.com%2Fauth%2Fcallback&scope=openid%20profile%20email&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256&state=state-123&login_hint=alice%40example.com"
        );
    }
}
