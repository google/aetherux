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

//! Compile-time resolution of server action endpoints.
//!
//! The `endpoints` section of `aether_app_config.json` says, per action URL,
//! whether mobile and web clients reach the developer's endpoint over
//! HTTP+JSON (the default) or gRPC:
//!
//! ```json
//! "endpoints": {
//!   "default": { "mobile": "http", "web": "http", "timeout_ms": 10000 },
//!   "routes": {
//!     "/api/checkout": { "mobile": "grpc" },
//!     "/api/orders/*": {
//!       "mobile": "grpc",
//!       "grpc_service": "orders.v1.OrderService",
//!       "grpc_method": "MutateOrder",
//!       "origin": "https://orders-api.example.com"
//!     }
//!   }
//! }
//! ```
//!
//! The JSX compiler calls [`EndpointsConfig::from_json`] and
//! [`EndpointsConfig::resolve`] and stamps the result into
//! `ServerActionParams` fields 12-16. The Kotlin compiler has a line-for-line
//! port (`EndpointsResolver.kt`); both run
//! `conformance/testdata/endpoint_resolution_corpus.json`, so keep them in
//! step.
//!
//! This module deliberately has no protobuf dependency: [`ResolvedEndpoint`]
//! is a plain struct and callers map [`Transport`] to `ActionTransport`.

use serde_json::{Map, Value};

use crate::route::{endpoint_pattern_specificity, normalize_endpoint_path, strip_endpoint_query};

/// gRPC path used when a route resolves to gRPC without naming a method and
/// the action URL is not itself a gRPC path.
pub const DEFAULT_GRPC_PATH: &str = "/aetherux.protocol.AetherActionService/SubmitAction";

/// Paths under this prefix belong to the Aether server and are never matched.
const RESERVED_PREFIX: &str = "/_aether";

/// How a server action reaches its endpoint on one platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transport {
    /// HTTP POST with a JSON body (the default).
    #[default]
    Http,
    /// gRPC (`AetherActionService.SubmitAction` or a configured method).
    Grpc,
}

impl Transport {
    /// Parses a config value, accepting the documented aliases
    /// (`grpc-web` for `grpc`; `json` / `http-json` for `http`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "http" | "http-json" | "json" => Some(Self::Http),
            "grpc" | "grpc-web" => Some(Self::Grpc),
            _ => None,
        }
    }

    /// The canonical spelling (`http` / `grpc`), as used by the conformance
    /// corpus.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Grpc => "grpc",
        }
    }
}

/// How a server action authenticates to its endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EndpointAuth {
    /// No authentication (the default).
    #[default]
    None,
    /// Cookie-based authentication.
    Cookie,
    /// Bearer token authentication.
    Bearer,
    /// Session-based authentication.
    Session,
}

impl EndpointAuth {
    /// Parses an `auth` value (`"none"`, `"cookie"`, `"bearer"`, `"session"`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "cookie" => Some(Self::Cookie),
            "bearer" => Some(Self::Bearer),
            "session" => Some(Self::Session),
            _ => None,
        }
    }

    /// The canonical spelling (`none` / `cookie` / `bearer` / `session`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Cookie => "cookie",
            Self::Bearer => "bearer",
            Self::Session => "session",
        }
    }

    /// Whether authentication is enabled (`self != Self::None`).
    pub fn is_enabled(self) -> bool {
        self != Self::None
    }
}

/// What a server action URL resolves to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedEndpoint {
    pub mobile: Transport,
    pub web: Transport,
    /// `/{package.Service}/{Method}`; empty unless either platform is gRPC.
    pub grpc_path: String,
    /// `scheme://host[:port]`; empty means the app's own origin.
    pub endpoint_origin: String,
    /// Request deadline; 0 means the client default.
    pub timeout_ms: u32,
    /// Authentication mode for the endpoint: the matching rule's `auth`, else `default`'s, else
    /// the app's top-level `auth` mode (see [`EndpointsConfig::from_app_config`]), else `none`.
    pub auth: EndpointAuth,
}

impl ResolvedEndpoint {
    /// Whether either platform uses gRPC.
    pub fn uses_grpc(&self) -> bool {
        self.mobile == Transport::Grpc || self.web == Transport::Grpc
    }
}

/// Which validation rule an `endpoints` section broke. The snake_case names
/// ([`EndpointsConfigErrorKind::as_str`]) are shared with the Kotlin port and
/// the conformance corpus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointsConfigErrorKind {
    /// A value has the wrong JSON type (e.g. `routes` is not an object).
    InvalidShape,
    /// A key that is not part of the schema (usually a typo).
    UnknownField,
    /// `mobile` / `web` is not `http` or `grpc` (or an alias).
    UnknownTransport,
    /// Only one of `grpc_service` / `grpc_method` is set.
    PartialGrpcMethod,
    /// `grpc_service` / `grpc_method` on a rule where neither platform is gRPC.
    GrpcFieldsWithoutGrpc,
    /// A `routes` key under `/_aether/`.
    ReservedRoute,
    /// `origin` is not `https://host[:port]` (or `http://localhost[:port]`).
    InvalidOrigin,
    /// `timeout_ms` is not a non-negative 32-bit integer.
    InvalidTimeout,
    /// `auth` is not `none`, `cookie`, `bearer`, or `session`.
    UnknownAuth,
}

impl EndpointsConfigErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidShape => "invalid_shape",
            Self::UnknownField => "unknown_field",
            Self::UnknownTransport => "unknown_transport",
            Self::PartialGrpcMethod => "partial_grpc_method",
            Self::GrpcFieldsWithoutGrpc => "grpc_fields_without_grpc",
            Self::ReservedRoute => "reserved_route",
            Self::InvalidOrigin => "invalid_origin",
            Self::InvalidTimeout => "invalid_timeout",
            Self::UnknownAuth => "unknown_auth",
        }
    }
}

/// A malformed `endpoints` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointsConfigError {
    pub kind: EndpointsConfigErrorKind,
    /// Human-readable detail naming the offending key.
    pub message: String,
}

impl std::fmt::Display for EndpointsConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "endpoints: {}", self.message)
    }
}

impl std::error::Error for EndpointsConfigError {}

fn config_error(kind: EndpointsConfigErrorKind, message: String) -> EndpointsConfigError {
    EndpointsConfigError { kind, message }
}

/// One `default` or `routes` entry. `None` fields inherit from `default`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct EndpointRule {
    mobile: Option<Transport>,
    web: Option<Transport>,
    grpc_service: Option<String>,
    grpc_method: Option<String>,
    origin: Option<String>,
    timeout_ms: Option<u32>,
    auth: Option<EndpointAuth>,
}

/// The parsed `endpoints` section. [`Default`] is the empty config: every
/// action is HTTP+JSON on both platforms.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EndpointsConfig {
    default: EndpointRule,
    /// `(pattern, rule)`, sorted by pattern so ties resolve identically in
    /// Rust and Kotlin regardless of JSON key order.
    routes: Vec<(String, EndpointRule)>,
    /// The app's top-level `auth` mode (`crate::auth`), which a URL inherits
    /// when neither its rule nor `default` names `auth`.
    app_auth: EndpointAuth,
}

const DEFAULT_FIELDS: &[&str] = &["mobile", "web", "timeout_ms", "auth"];
const ROUTE_FIELDS: &[&str] =
    &["mobile", "web", "grpc_service", "grpc_method", "origin", "timeout_ms", "auth"];

impl EndpointsConfig {
    /// Parses and validates the value of the `endpoints` key. `null` is the
    /// empty config.
    pub fn from_json(value: &Value) -> Result<Self, EndpointsConfigError> {
        let obj = match value {
            Value::Null => return Ok(Self::default()),
            Value::Object(obj) => obj,
            _ => {
                return Err(config_error(
                    EndpointsConfigErrorKind::InvalidShape,
                    "`endpoints` must be an object".to_string(),
                ))
            }
        };
        for key in obj.keys() {
            if key != "default" && key != "routes" {
                return Err(config_error(
                    EndpointsConfigErrorKind::UnknownField,
                    format!("unknown key `{key}` (expected `default` or `routes`)"),
                ));
            }
        }
        let default = match obj.get("default") {
            None | Some(Value::Null) => EndpointRule::default(),
            Some(v) => parse_rule(v, "default", DEFAULT_FIELDS)?,
        };
        let mut routes = Vec::new();
        match obj.get("routes") {
            None | Some(Value::Null) => {}
            Some(Value::Object(map)) => {
                for (pattern, v) in map {
                    let where_ = format!("routes[\"{pattern}\"]");
                    if is_reserved(&normalize_endpoint_path(strip_endpoint_query(pattern))) {
                        return Err(config_error(
                            EndpointsConfigErrorKind::ReservedRoute,
                            format!(
                                "{where_}: paths under `/_aether/` belong to the Aether server"
                            ),
                        ));
                    }
                    let rule = parse_rule(v, &where_, ROUTE_FIELDS)?;
                    validate_grpc_fields(&rule, &default, &where_)?;
                    routes.push((pattern.clone(), rule));
                }
            }
            Some(_) => {
                return Err(config_error(
                    EndpointsConfigErrorKind::InvalidShape,
                    "`endpoints.routes` must be an object".to_string(),
                ))
            }
        }
        routes.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Self { default, routes, app_auth: EndpointAuth::None })
    }

    /// Parses the `endpoints` key of a whole `aether_app_config.json` value;
    /// a missing key is the empty config. URLs whose rules name no `auth`
    /// inherit the top-level `auth` mode. A malformed top-level `auth` counts
    /// as `none` here; `crate::auth::AuthPolicy` reports it.
    pub fn from_app_config(app_config: &Value) -> Result<Self, EndpointsConfigError> {
        let config =
            app_config.get("endpoints").map_or_else(|| Ok(Self::default()), Self::from_json)?;
        let app_auth = crate::auth::parse_app_auth(app_config).map(|a| a.mode).unwrap_or_default();
        Ok(config.with_app_auth(app_auth))
    }

    /// This config with `app_auth` as the mode URLs inherit when neither their
    /// rule nor `default` names `auth`.
    pub fn with_app_auth(mut self, app_auth: EndpointAuth) -> Self {
        self.app_auth = app_auth;
        self
    }

    /// Resolves a server action URL (a `/` path or an absolute `http(s)://`
    /// URL, optionally with `?query` / `#fragment`).
    ///
    /// Routes match exact patterns first, then the longest `*` prefix, then
    /// `default`. Paths under `/_aether/` are never matched (not even by
    /// `default`) and stay HTTP+JSON.
    pub fn resolve(&self, url: &str) -> ResolvedEndpoint {
        let (url_origin, path) = split_origin(url.trim());
        let clean = strip_endpoint_query(path);
        let norm = normalize_endpoint_path(clean);
        let mut resolved = ResolvedEndpoint {
            endpoint_origin: url_origin.to_string(),
            auth: self.app_auth,
            ..Default::default()
        };
        if is_reserved(&norm) {
            return resolved;
        }

        let mut best: Option<(usize, &EndpointRule)> = None;
        for (pattern, rule) in &self.routes {
            if let Some(score) = endpoint_pattern_specificity(clean, &norm, pattern) {
                // Strictly greater: `routes` is sorted, so the first pattern
                // wins a tie.
                if best.is_none_or(|(b, _)| score > b) {
                    best = Some((score, rule));
                }
            }
        }
        let rule = best.map(|(_, r)| r);
        let pick = |f: fn(&EndpointRule) -> Option<Transport>| {
            rule.and_then(f).or(f(&self.default)).unwrap_or_default()
        };
        resolved.mobile = pick(|r| r.mobile);
        resolved.web = pick(|r| r.web);
        resolved.timeout_ms =
            rule.and_then(|r| r.timeout_ms).or(self.default.timeout_ms).unwrap_or(0);
        resolved.auth = rule.and_then(|r| r.auth).or(self.default.auth).unwrap_or(self.app_auth);
        if let Some(origin) = rule.and_then(|r| r.origin.as_deref()) {
            resolved.endpoint_origin = origin.to_string();
        }
        if resolved.uses_grpc() {
            resolved.grpc_path = match rule
                .and_then(|r| Some((r.grpc_service.as_deref()?, r.grpc_method.as_deref()?)))
            {
                Some((service, method)) => format!("/{service}/{method}"),
                None if is_grpc_path(&norm) => norm,
                None => DEFAULT_GRPC_PATH.to_string(),
            };
        }
        resolved
    }

    /// Whether any URL can resolve to gRPC on web: `default` or some route
    /// sets `"web": "grpc"`. Such an app needs the lazy `grpc` web plugin,
    /// which the server and the bundler then enable unless `web.plugins`
    /// configures it explicitly.
    pub fn uses_web_grpc(&self) -> bool {
        self.default.web == Some(Transport::Grpc)
            || self.routes.iter().any(|(_, rule)| rule.web == Some(Transport::Grpc))
    }

    /// Whether `default` or any route enables authentication (`auth` other than `"none"`).
    pub fn uses_auth(&self) -> bool {
        self.default.auth.is_some_and(EndpointAuth::is_enabled)
            || self.routes.iter().any(|(_, rule)| rule.auth.is_some_and(EndpointAuth::is_enabled))
    }

    /// The `origin`s of routes whose resolved `auth` is enabled, normalized
    /// (lowercase, no trailing `/`): the endpoint origins credentials may go
    /// to besides the app's own (`crate::auth::AuthPolicy::origins`).
    pub fn auth_origins(&self) -> Vec<String> {
        let mut origins: Vec<String> = self
            .routes
            .iter()
            .filter(|(_, rule)| {
                rule.auth.or(self.default.auth).unwrap_or(self.app_auth).is_enabled()
            })
            .filter_map(|(_, rule)| rule.origin.as_deref().map(crate::auth::normalize_origin))
            .collect();
        origins.sort();
        origins.dedup();
        origins
    }
}

/// Whether `url` is something a server action can target: a `/` path or an
/// absolute `http://` / `https://` URL. Bare names (`"checkout"`) and
/// relative paths are not; nothing on the server maps them to a handler.
pub fn is_valid_action_url(url: &str) -> bool {
    let url = url.trim();
    url.starts_with('/') || url.starts_with("https://") || url.starts_with("http://")
}

fn parse_rule(
    value: &Value,
    where_: &str,
    allowed: &[&str],
) -> Result<EndpointRule, EndpointsConfigError> {
    let Value::Object(obj) = value else {
        return Err(config_error(
            EndpointsConfigErrorKind::InvalidShape,
            format!("{where_} must be an object"),
        ));
    };
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(config_error(
                EndpointsConfigErrorKind::UnknownField,
                format!("{where_}: unknown key `{key}` (expected one of {})", allowed.join(", ")),
            ));
        }
    }
    let rule = EndpointRule {
        mobile: parse_transport(obj, "mobile", where_)?,
        web: parse_transport(obj, "web", where_)?,
        grpc_service: parse_string(obj, "grpc_service", where_)?,
        grpc_method: parse_string(obj, "grpc_method", where_)?,
        origin: parse_string(obj, "origin", where_)?,
        timeout_ms: parse_timeout(obj, where_)?,
        auth: parse_auth(obj, where_)?,
    };
    if rule.grpc_service.is_some() != rule.grpc_method.is_some() {
        return Err(config_error(
            EndpointsConfigErrorKind::PartialGrpcMethod,
            format!("{where_}: set both `grpc_service` and `grpc_method`, or neither"),
        ));
    }
    if let Some(origin) = &rule.origin {
        if !is_valid_origin(origin) {
            return Err(config_error(
                EndpointsConfigErrorKind::InvalidOrigin,
                format!(
                    "{where_}: `origin` \"{origin}\" must be `https://host[:port]` (or \
                     `http://localhost[:port]`) with no path"
                ),
            ));
        }
    }
    Ok(rule)
}

fn validate_grpc_fields(
    rule: &EndpointRule,
    default: &EndpointRule,
    where_: &str,
) -> Result<(), EndpointsConfigError> {
    if rule.grpc_service.is_none() {
        return Ok(());
    }
    let mobile = rule.mobile.or(default.mobile).unwrap_or_default();
    let web = rule.web.or(default.web).unwrap_or_default();
    if mobile != Transport::Grpc && web != Transport::Grpc {
        return Err(config_error(
            EndpointsConfigErrorKind::GrpcFieldsWithoutGrpc,
            format!(
                "{where_}: `grpc_service` / `grpc_method` need `mobile` or `web` set to `grpc`"
            ),
        ));
    }
    Ok(())
}

fn parse_transport(
    obj: &Map<String, Value>,
    key: &str,
    where_: &str,
) -> Result<Option<Transport>, EndpointsConfigError> {
    let Some(raw) = parse_string(obj, key, where_)? else {
        return Ok(None);
    };
    Transport::parse(&raw).map(Some).ok_or_else(|| {
        config_error(
            EndpointsConfigErrorKind::UnknownTransport,
            format!("{where_}: `{key}` is \"{raw}\"; expected \"http\" or \"grpc\""),
        )
    })
}

fn parse_string(
    obj: &Map<String, Value>,
    key: &str,
    where_: &str,
) -> Result<Option<String>, EndpointsConfigError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.trim().to_string())),
        Some(_) => Err(config_error(
            EndpointsConfigErrorKind::InvalidShape,
            format!("{where_}: `{key}` must be a non-empty string"),
        )),
    }
}

fn parse_timeout(
    obj: &Map<String, Value>,
    where_: &str,
) -> Result<Option<u32>, EndpointsConfigError> {
    match obj.get("timeout_ms") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).map(Some).ok_or_else(|| {
            config_error(
                EndpointsConfigErrorKind::InvalidTimeout,
                format!("{where_}: `timeout_ms` must be a non-negative integer"),
            )
        }),
    }
}

fn parse_auth(
    obj: &Map<String, Value>,
    where_: &str,
) -> Result<Option<EndpointAuth>, EndpointsConfigError> {
    let Some(raw) = parse_string(obj, "auth", where_)? else {
        return Ok(None);
    };
    EndpointAuth::parse(&raw).map(Some).ok_or_else(|| {
        config_error(
            EndpointsConfigErrorKind::UnknownAuth,
            format!(
                "{where_}: `auth` is \"{raw}\"; expected \"none\", \"cookie\", \"bearer\", or \"session\""
            ),
        )
    })
}

/// `https://host[:port]`, or plain-HTTP loopback for local development.
pub(crate) fn is_valid_origin(origin: &str) -> bool {
    let origin = origin.strip_suffix('/').unwrap_or(origin);
    let host = if let Some(rest) = origin.strip_prefix("https://") {
        rest
    } else if let Some(rest) = origin.strip_prefix("http://") {
        let name = rest.split(':').next().unwrap_or("");
        if name != "localhost" && name != "127.0.0.1" {
            return false;
        }
        rest
    } else {
        return false;
    };
    !host.is_empty() && !host.contains(['/', '?', '#', '@', ' '])
}

/// Splits an absolute `http(s)://host/path` URL into its origin and path.
/// Anything else is all path with an empty origin.
fn split_origin(url: &str) -> (&str, &str) {
    let Some(scheme_len) =
        ["https://", "http://"].iter().find(|s| url.starts_with(**s)).map(|s| s.len())
    else {
        return ("", url);
    };
    match url[scheme_len..].find(['/', '?', '#']) {
        Some(i) => url.split_at(scheme_len + i),
        None => (url, "/"),
    }
}

fn is_reserved(norm_path: &str) -> bool {
    norm_path == RESERVED_PREFIX || norm_path.starts_with("/_aether/")
}

/// `/{package.Service}/{Method}`: exactly two non-empty segments, the first
/// containing a `.`.
fn is_grpc_path(norm_path: &str) -> bool {
    let mut segments = norm_path[1..].split('/');
    match (segments.next(), segments.next(), segments.next()) {
        (Some(service), Some(method), None) => {
            !service.is_empty() && !method.is_empty() && service.contains('.')
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(v: Value) -> EndpointsConfig {
        EndpointsConfig::from_json(&v).expect("valid config")
    }

    #[test]
    fn empty_config_is_http_everywhere() {
        let r = EndpointsConfig::default().resolve("/api/checkout");
        assert_eq!(r, ResolvedEndpoint::default());
        assert!(!r.uses_grpc());
    }

    #[test]
    fn exact_beats_glob_and_longest_prefix_wins() {
        let c = config(json!({
            "routes": {
                "/api/*": { "mobile": "grpc" },
                "/api/orders/*": { "mobile": "grpc", "web": "grpc",
                    "grpc_service": "orders.v1.OrderService", "grpc_method": "MutateOrder" },
                "/api/orders/legacy": { "mobile": "http" }
            }
        }));
        assert_eq!(c.resolve("/api/cart").grpc_path, DEFAULT_GRPC_PATH);
        assert_eq!(c.resolve("/api/orders/7").grpc_path, "/orders.v1.OrderService/MutateOrder");
        assert_eq!(c.resolve("/api/orders/legacy").mobile, Transport::Http);
        assert_eq!(c.resolve("/other").mobile, Transport::Http);
    }

    #[test]
    fn route_fields_inherit_from_default() {
        let c = config(json!({
            "default": { "mobile": "grpc", "timeout_ms": 3000 },
            "routes": { "/api/slow": { "timeout_ms": 9000 } }
        }));
        let r = c.resolve("/api/slow?x=1");
        assert_eq!((r.mobile, r.web, r.timeout_ms), (Transport::Grpc, Transport::Http, 9000));
        assert_eq!(c.resolve("/api/fast").timeout_ms, 3000);
    }

    #[test]
    fn absolute_url_origin_and_reserved_paths() {
        let c = config(json!({ "default": { "mobile": "grpc" } }));
        let r = c.resolve("https://api.example.com/payments.v1.Pay/Charge#f");
        assert_eq!(r.endpoint_origin, "https://api.example.com");
        assert_eq!(r.grpc_path, "/payments.v1.Pay/Charge");
        assert_eq!(c.resolve("/_aether/anything"), ResolvedEndpoint::default());
    }

    #[test]
    fn aliases_and_errors() {
        assert_eq!(Transport::parse("grpc-web"), Some(Transport::Grpc));
        assert_eq!(Transport::parse("json"), Some(Transport::Http));
        let err = EndpointsConfig::from_json(&json!({ "default": { "mobile": "rest" } }));
        assert_eq!(err.unwrap_err().kind, EndpointsConfigErrorKind::UnknownTransport);
    }

    #[test]
    fn web_grpc_is_detected_on_default_or_any_route() {
        assert!(!EndpointsConfig::default().uses_web_grpc());
        assert!(!config(json!({ "default": { "mobile": "grpc" } })).uses_web_grpc());
        assert!(config(json!({ "default": { "web": "grpc-web" } })).uses_web_grpc());
        assert!(config(json!({
            "routes": { "/a": { "mobile": "grpc" }, "/b/*": { "web": "grpc" } }
        }))
        .uses_web_grpc());
    }

    #[test]
    fn action_url_shapes() {
        assert!(is_valid_action_url("/api/x"));
        assert!(is_valid_action_url("https://api.example.com/x"));
        assert!(!is_valid_action_url("checkout"));
        assert!(!is_valid_action_url("api/checkout"));
    }

    /// Runs `conformance/testdata/endpoint_resolution_corpus.json`, the table
    /// the Kotlin port runs too.
    #[test]
    fn conformance_corpus() {
        const CORPUS: &str = include_str!(env!("ENDPOINT_RESOLUTION_CORPUS_JSON"));
        let corpus: Value = serde_json::from_str(CORPUS).expect("corpus parses");
        let cases = corpus["cases"].as_array().expect("cases array");
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().expect("case name");
            let parsed = EndpointsConfig::from_json(&case["config"]);
            if let Some(kind) = case.get("expect_error").and_then(Value::as_str) {
                let err = parsed.expect_err(name);
                assert_eq!(err.kind.as_str(), kind, "{name}: {err}");
                continue;
            }
            let mut config = parsed.unwrap_or_else(|e| panic!("{name}: {e}"));
            if let Some(app_auth) = case.get("app_auth").and_then(Value::as_str) {
                config = config.with_app_auth(EndpointAuth::parse(app_auth).expect("app_auth"));
            }
            for check in case["resolve"].as_array().expect("resolve array") {
                let url = check["url"].as_str().expect("url");
                let r = config.resolve(url);
                let mut got = json!({
                    "mobile": r.mobile.as_str(),
                    "web": r.web.as_str(),
                    "grpc_path": r.grpc_path,
                    "endpoint_origin": r.endpoint_origin,
                    "timeout_ms": r.timeout_ms,
                });
                if check["expect"].get("auth").is_some() {
                    got["auth"] = Value::String(r.auth.as_str().to_string());
                }
                assert_eq!(got, check["expect"], "{name}: {url}");
            }
        }
    }
}
