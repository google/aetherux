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

//! The credential verifiers `server.auth.verifier` selects.
//!
//! - [`SessionEndpointAuthenticator`]: asks the app's own backend ("forward auth"), the recommended
//!   default and the escape hatch for any custom logic.
//! - [`TrustedHeaderAuthenticator`]: reads the identity a fronting proxy (IAP, Cloudflare Access,
//!   oauth2-proxy) adds, anchored by a shared secret.
//! - The dev-only static verifier is [`super::StaticCredentialsAuthenticator`], loaded from
//!   `auth.dev.json` by [`super::config`].

use std::time::Duration;

use axum::http::{HeaderMap, HeaderName};
use serde_json::Value;

use super::{AuthAccountSummary, AuthError, Authenticator, Principal};

/// Where a [`Principal`]'s fields come from in a verifier's JSON reply
/// (`server.auth.principal`): dotted paths such as `"user.name"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrincipalMapping {
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub avatar_url: String,
    pub accounts: String,
}

impl Default for PrincipalMapping {
    fn default() -> Self {
        Self {
            id: "id".into(),
            display_name: "displayName".into(),
            email: "email".into(),
            avatar_url: "avatarUrl".into(),
            accounts: "accounts".into(),
        }
    }
}

fn at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').filter(|p| !p.is_empty()).try_fold(value, |v, key| v.get(key))
}

fn scalar_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl PrincipalMapping {
    /// The principal a verifier's JSON reply describes, or `None` when it names
    /// no account id. Every other field of the reply becomes a server-side
    /// claim (never projected into `sys.auth.*`).
    pub fn principal_from(&self, body: &Value) -> Option<Principal> {
        let id = scalar_string(at_path(body, &self.id))?;
        let email = scalar_string(at_path(body, &self.email));
        let display_name = scalar_string(at_path(body, &self.display_name))
            .or_else(|| email.clone())
            .unwrap_or_else(|| id.clone());
        let mut principal = Principal::new(id, display_name);
        principal.email = email;
        principal.avatar_url = scalar_string(at_path(body, &self.avatar_url));
        if let Some(Value::Array(items)) = at_path(body, &self.accounts) {
            principal.accounts = items
                .iter()
                .filter_map(|item| serde_json::from_value::<AuthAccountSummary>(item.clone()).ok())
                .filter(|a| !a.id.is_empty())
                .collect();
        }
        if let Value::Object(map) = body {
            principal.claims = map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        }
        Some(principal)
    }
}

/// What a session endpoint's reply means (status and body), independent of
/// the transport so it can be tested without a network.
pub(crate) fn interpret_session_reply(
    status: u16,
    body: &str,
    mapping: &PrincipalMapping,
) -> Result<Option<Principal>, AuthError> {
    match status {
        204 => Ok(None),
        200 => {
            let value: Value = serde_json::from_str(body)
                .map_err(|_| AuthError::unavailable("session endpoint returned malformed JSON"))?;
            if value.get("signed_in").and_then(Value::as_bool) == Some(false) {
                return Ok(None);
            }
            mapping
                .principal_from(&value)
                .map(Some)
                .ok_or_else(|| AuthError::unavailable("session endpoint reply names no account id"))
        }
        401 => Err(AuthError::unauthenticated("session is invalid or expired")),
        403 => Err(AuthError::forbidden("account is not permitted")),
        other => Err(AuthError::unavailable(format!("session endpoint answered HTTP {other}"))),
    }
}

/// `server.auth.verifier = {"type": "session_endpoint", ...}`: forwards the
/// allowed credential headers to the app's backend and maps its reply.
pub struct SessionEndpointAuthenticator {
    url: String,
    forward_headers: Vec<HeaderName>,
    mapping: PrincipalMapping,
    agent: ureq::Agent,
}

impl SessionEndpointAuthenticator {
    pub fn new(
        url: String,
        forward_headers: Vec<HeaderName>,
        timeout: Duration,
        mapping: PrincipalMapping,
    ) -> Self {
        let agent = ureq::AgentBuilder::new().timeout(timeout).redirects(0).build();
        Self { url, forward_headers, mapping, agent }
    }

    pub fn forward_headers(&self) -> &[HeaderName] {
        &self.forward_headers
    }
}

#[async_trait::async_trait]
impl Authenticator for SessionEndpointAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        let mut forwarded: Vec<(String, String)> = Vec::new();
        for name in &self.forward_headers {
            for value in headers.get_all(name) {
                if let Ok(v) = value.to_str() {
                    forwarded.push((name.as_str().to_string(), v.to_string()));
                }
            }
        }
        // No credentials, nothing to ask: the request is anonymous.
        if forwarded.is_empty() {
            return Ok(None);
        }
        let agent = self.agent.clone();
        let url = self.url.clone();
        let reply = tokio::task::spawn_blocking(move || {
            let mut req = agent.get(&url).set("Accept", "application/json");
            for (name, value) in &forwarded {
                req = req.set(name, value);
            }
            match req.call() {
                Ok(resp) => {
                    let status = resp.status();
                    Ok((status, resp.into_string().unwrap_or_default()))
                }
                Err(ureq::Error::Status(status, resp)) => {
                    Ok((status, resp.into_string().unwrap_or_default()))
                }
                Err(ureq::Error::Transport(t)) => Err(t.kind().to_string()),
            }
        })
        .await
        .map_err(|_| AuthError::unavailable("session endpoint call was cancelled"))?;
        match reply {
            Ok((status, body)) => interpret_session_reply(status, &body, &self.mapping),
            Err(kind) => {
                eprintln!("⚠️  [server.auth] session endpoint unreachable ({kind})");
                Err(AuthError::unavailable("session endpoint unreachable"))
            }
        }
    }
}

/// Header names a [`TrustedHeaderAuthenticator`] reads.
#[derive(Clone, Debug)]
pub struct TrustedHeaders {
    pub id: HeaderName,
    pub email: Option<HeaderName>,
    pub display_name: Option<HeaderName>,
    pub avatar_url: Option<HeaderName>,
}

/// `server.auth.verifier = {"type": "trusted_header", ...}`: the identity a
/// fronting proxy adds. The proxy must also send `proxy_secret` (a header with
/// a secret value); without it the identity headers are refused, since any
/// client could send them.
pub struct TrustedHeaderAuthenticator {
    headers: TrustedHeaders,
    secret_header: HeaderName,
    secret_value: String,
    strip_prefix: Option<String>,
}

impl TrustedHeaderAuthenticator {
    pub fn new(
        headers: TrustedHeaders,
        secret_header: HeaderName,
        secret_value: String,
        strip_prefix: Option<String>,
    ) -> Self {
        Self { headers, secret_header, secret_value, strip_prefix }
    }

    fn read(&self, headers: &HeaderMap, name: &HeaderName) -> Option<String> {
        let raw = headers.get(name)?.to_str().ok()?.trim();
        let value = match &self.strip_prefix {
            Some(prefix) => raw.strip_prefix(prefix.as_str()).unwrap_or(raw),
            None => raw,
        };
        (!value.is_empty()).then(|| value.to_string())
    }
}

/// Compares two secrets in time independent of where they differ.
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[async_trait::async_trait]
impl Authenticator for TrustedHeaderAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        let presented = headers.get(&self.secret_header).map(|v| v.as_bytes()).unwrap_or_default();
        let from_proxy = constant_time_eq(presented, self.secret_value.as_bytes());
        let id = self.read(headers, &self.headers.id);
        if !from_proxy {
            return if id.is_some() {
                Err(AuthError::unauthenticated("identity headers did not come from the proxy"))
            } else {
                Ok(None)
            };
        }
        let Some(id) = id else {
            return Ok(None);
        };
        let email = self.headers.email.as_ref().and_then(|h| self.read(headers, h));
        let display_name = self
            .headers
            .display_name
            .as_ref()
            .and_then(|h| self.read(headers, h))
            .or_else(|| email.clone())
            .unwrap_or_else(|| id.clone());
        let mut principal = Principal::new(id, display_name);
        principal.email = email;
        principal.avatar_url = self.headers.avatar_url.as_ref().and_then(|h| self.read(headers, h));
        Ok(Some(principal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn session_replies_map_to_outcomes() {
        let m = PrincipalMapping {
            id: "user.id".into(),
            display_name: "user.name".into(),
            email: "user.email".into(),
            avatar_url: "user.picture".into(),
            accounts: "accounts".into(),
        };
        let body = r#"{"user":{"id":"u_ada","name":"Ada","email":"ada@example.com"},
            "accounts":[{"id":"u_ada","displayName":"Ada"},{"id":"u_bob","displayName":"Bob"}],
            "access_token":"SECRET"}"#;
        let p = interpret_session_reply(200, body, &m).unwrap().unwrap();
        assert_eq!(p.account_id, "u_ada");
        assert_eq!(p.display_name, "Ada");
        assert_eq!(p.email.as_deref(), Some("ada@example.com"));
        assert_eq!(p.accounts.len(), 2);
        // Extra fields are claims, which never reach `sys.auth.*`.
        assert!(p.claims.contains_key("access_token"));
        let seed = super::super::AuthStateSeed::from_principal(Some(p));
        assert!(!seed.accounts_json().to_string().contains("SECRET"));
        assert!(!seed.account_json().to_string().contains("SECRET"));

        assert_eq!(interpret_session_reply(204, "", &m).unwrap(), None);
        assert_eq!(interpret_session_reply(200, r#"{"signed_in":false}"#, &m).unwrap(), None);
        assert!(matches!(interpret_session_reply(401, "", &m), Err(AuthError::Unauthenticated(_))));
        assert!(matches!(interpret_session_reply(403, "", &m), Err(AuthError::Forbidden(_))));
        for (status, body) in [(500, ""), (200, "not json"), (200, r#"{"user":{}}"#), (302, "")] {
            assert!(
                matches!(interpret_session_reply(status, body, &m), Err(AuthError::Unavailable(_))),
                "{status} {body}"
            );
        }
    }

    #[tokio::test]
    async fn session_endpoint_skips_the_call_without_credentials() {
        let a = SessionEndpointAuthenticator::new(
            "http://127.0.0.1:9/never".into(),
            vec![axum::http::header::COOKIE],
            Duration::from_millis(50),
            PrincipalMapping::default(),
        );
        assert_eq!(a.authenticate(&HeaderMap::new()).await.unwrap(), None);
        // With a cookie it calls, and an unreachable endpoint is `Unavailable`.
        let mut h = HeaderMap::new();
        h.insert(axum::http::header::COOKIE, HeaderValue::from_static("sid=1"));
        assert!(matches!(a.authenticate(&h).await, Err(AuthError::Unavailable(_))));
    }

    #[tokio::test]
    async fn trusted_headers_need_the_proxy_secret() {
        let a = TrustedHeaderAuthenticator::new(
            TrustedHeaders {
                id: HeaderName::from_static("x-goog-authenticated-user-id"),
                email: Some(HeaderName::from_static("x-goog-authenticated-user-email")),
                display_name: None,
                avatar_url: None,
            },
            HeaderName::from_static("x-aether-proxy-secret"),
            "s3cret".into(),
            Some("accounts.google.com:".into()),
        );
        let mut h = HeaderMap::new();
        h.insert(
            "x-goog-authenticated-user-id",
            HeaderValue::from_static("accounts.google.com:1234"),
        );
        h.insert(
            "x-goog-authenticated-user-email",
            HeaderValue::from_static("accounts.google.com:ada@example.com"),
        );
        // Forged: identity headers without the proxy's secret.
        assert!(matches!(a.authenticate(&h).await, Err(AuthError::Unauthenticated(_))));
        h.insert("x-aether-proxy-secret", HeaderValue::from_static("wrong"));
        assert!(a.authenticate(&h).await.is_err());
        h.insert("x-aether-proxy-secret", HeaderValue::from_static("s3cret"));
        let p = a.authenticate(&h).await.unwrap().unwrap();
        assert_eq!(p.account_id, "1234");
        assert_eq!(p.display_name, "ada@example.com");
        // From the proxy but signed out: anonymous.
        let mut anon = HeaderMap::new();
        anon.insert("x-aether-proxy-secret", HeaderValue::from_static("s3cret"));
        assert_eq!(a.authenticate(&anon).await.unwrap(), None);
        assert_eq!(a.authenticate(&HeaderMap::new()).await.unwrap(), None);
    }
}
