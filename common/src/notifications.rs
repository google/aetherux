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

//! Push notification configuration (`notifications` in `aether_app_config.json`),
//! payload validation, and tap-routing rules (`conformance/STATE_SEMANTICS.md` §25).
//!
//! By convention, `"notifications": true` (or an object omitting the endpoint URLs)
//! uses Aether's versioned production endpoints automatically:
//! - `register_endpoint`: `"/_aether/api/v1/push/register"`
//! - `unregister_endpoint`: `"/_aether/api/v1/push/unregister"`
//!
//! Apps that store push tokens on an external backend may override either endpoint
//! with a custom `/` path or an `https://` origin URL (`http://localhost[:port]` in
//! local development). When `auth` is enabled, any custom origin on a push endpoint
//! is automatically added to `AuthPolicy.origins`.
//!
//! Everything defaults off, and a developer host (`"app_kind": "dev_host"`) cannot
//! enable `notifications`.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value};

use crate::auth::normalize_origin;
use crate::endpoints::is_valid_origin;
use crate::route::{route_pattern_matches, route_trust_key};

/// Default versioned endpoint for registering a push token on `aether_server`.
pub const DEFAULT_PUSH_REGISTER_ENDPOINT: &str = "/_aether/api/v1/push/register";

/// Default versioned endpoint for unregistering a push token on `aether_server`.
pub const DEFAULT_PUSH_UNREGISTER_ENDPOINT: &str = "/_aether/api/v1/push/unregister";

/// Default URL path where `aether_server` and static web builds serve the web push service worker.
pub const DEFAULT_SERVICE_WORKER_PATH: &str = "/_aether/sw.js";

/// Default Android push transport name when `notifications` is enabled.
pub const DEFAULT_ANDROID_PUSH_TRANSPORT: &str = "fcm";

/// Maximum number of notification IDs retained in [`NotificationTapDeduper`] to suppress
/// duplicate taps.
const MAX_TRACKED_NOTIFICATION_IDS: usize = 256;

/// How foreground push arrivals are handled (`notifications.foreground`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationsForeground {
    /// Display the system notification banner (the default).
    #[default]
    Banner,
    /// Suppress the system banner and run the root screen's `onNotification` action with
    /// `$event = { id, route, params, title, body }`.
    Action,
}

impl NotificationsForeground {
    /// Canonical config / wire spelling (`"banner"` or `"action"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Banner => "banner",
            Self::Action => "action",
        }
    }

    /// Parses `"banner"` or `"action"`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "banner" => Some(Self::Banner),
            "action" => Some(Self::Action),
            _ => None,
        }
    }
}

/// Android notification channel importance (`notifications.android.channels[].importance`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationChannelImportance {
    Min,
    Low,
    #[default]
    Default,
    High,
}

impl NotificationChannelImportance {
    /// Canonical config / wire spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Low => "low",
            Self::Default => "default",
            Self::High => "high",
        }
    }

    /// Parses `"min"`, `"low"`, `"default"`, or `"high"`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "min" => Some(Self::Min),
            "low" => Some(Self::Low),
            "default" => Some(Self::Default),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// One Android notification channel declared in `notifications.android.channels`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationChannelPolicy {
    pub id: String,
    pub name: String,
    pub importance: NotificationChannelImportance,
    pub description: String,
}

/// Android-specific push settings (`notifications.android`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AndroidNotificationsPolicy {
    /// Transport adapter identifier (`"fcm"` by default when `notifications` is enabled).
    pub transport: String,
    /// Channels created automatically at SDK initialization on Android 8.0+ (API 26+).
    pub channels: Vec<NotificationChannelPolicy>,
}

/// Web-specific push settings (`notifications.web`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebNotificationsPolicy {
    /// Base64url-encoded P-256 public key passed as `applicationServerKey` to
    /// `PushManager.subscribe`.
    pub vapid_public_key: String,
}

/// Validated `notifications` policy from `aether_app_config.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationsPolicy {
    pub enabled: bool,
    pub register_endpoint: String,
    pub unregister_endpoint: String,
    pub foreground: NotificationsForeground,
    pub android: AndroidNotificationsPolicy,
    pub web: WebNotificationsPolicy,
}

const TOP_KEYS: &[&str] =
    &["enabled", "register_endpoint", "unregister_endpoint", "foreground", "android", "web"];
const ANDROID_KEYS: &[&str] = &["transport", "channels"];
const CHANNEL_KEYS: &[&str] = &["id", "name", "importance", "description"];
const WEB_KEYS: &[&str] = &["vapid_public_key"];

impl NotificationsPolicy {
    /// Reads and validates `notifications` from a parsed `aether_app_config.json`.
    /// Missing, `null`, or `false` returns the closed default (`enabled: false`).
    /// `true` or an object enables push notifications with convention-over-config
    /// `/_aether/api/v1/push/{register,unregister}` defaults.
    pub fn from_app_config(config: &Value) -> Result<Self, String> {
        match config.get("notifications") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(Self::default()),
            Some(Value::Bool(true)) => Ok(Self {
                enabled: true,
                register_endpoint: DEFAULT_PUSH_REGISTER_ENDPOINT.to_string(),
                unregister_endpoint: DEFAULT_PUSH_UNREGISTER_ENDPOINT.to_string(),
                foreground: NotificationsForeground::Banner,
                android: AndroidNotificationsPolicy {
                    transport: DEFAULT_ANDROID_PUSH_TRANSPORT.to_string(),
                    channels: Vec::new(),
                },
                web: WebNotificationsPolicy::default(),
            }),
            Some(Value::Object(obj)) => parse_notifications_object(obj),
            Some(other) => {
                Err(format!("`notifications` must be a boolean or an object, not {other}"))
            }
        }
    }

    /// Whether push notifications are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Normalized external `scheme://host[:port]` origins referenced by `register_endpoint`
    /// and `unregister_endpoint`. Added to `AuthPolicy.origins` when `auth` is enabled.
    pub fn auth_origins(&self) -> Vec<String> {
        if !self.enabled {
            return Vec::new();
        }
        let mut origins = Vec::new();
        for endpoint in [&self.register_endpoint, &self.unregister_endpoint] {
            if let Some(origin) = endpoint_origin(endpoint) {
                let norm = normalize_origin(origin);
                if !origins.contains(&norm) {
                    origins.push(norm);
                }
            }
        }
        origins.sort();
        origins.dedup();
        origins
    }

    /// Serializes the policy as the JSON tag full web pages carry (`__AE_NOTIFICATIONS__`),
    /// or `None` when `notifications` is disabled or malformed.
    pub fn page_json_for_app_config(config: &Value) -> Option<String> {
        Self::page_json_for_app_config_with_routes(config, &[])
    }

    /// Same as [`Self::page_json_for_app_config`], including canonical `routes` when supplied
    /// so the web runtime can validate tap-routing targets before the SPA bundle is fetched.
    pub fn page_json_for_app_config_with_routes(
        config: &Value,
        app_routes: &[String],
    ) -> Option<String> {
        let policy = Self::from_app_config(config).ok()?;
        if !policy.is_enabled() {
            return None;
        }
        let mut json = serde_json::json!({
            "register_endpoint": policy.register_endpoint,
            "unregister_endpoint": policy.unregister_endpoint,
            "foreground": policy.foreground.as_str(),
        });
        if !policy.web.vapid_public_key.is_empty() {
            json["vapid_public_key"] = Value::String(policy.web.vapid_public_key);
        }
        if !app_routes.is_empty() {
            json["routes"] = serde_json::json!(app_routes);
        }
        Some(json.to_string())
    }
}

fn parse_notifications_object(obj: &Map<String, Value>) -> Result<NotificationsPolicy, String> {
    if let Some(unknown) = obj.keys().find(|k| !TOP_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`notifications.{unknown}` is not a notifications setting; expected one of {}",
            TOP_KEYS.join(", ")
        ));
    }
    let enabled = match obj.get("enabled") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        Some(other) => {
            return Err(format!("`notifications.enabled` must be true or false, not {other}"))
        }
    };
    let register_endpoint = match obj.get("register_endpoint") {
        None | Some(Value::Null) => DEFAULT_PUSH_REGISTER_ENDPOINT.to_string(),
        Some(raw) => validate_push_endpoint(raw, "notifications.register_endpoint")?,
    };
    let unregister_endpoint = match obj.get("unregister_endpoint") {
        None | Some(Value::Null) => DEFAULT_PUSH_UNREGISTER_ENDPOINT.to_string(),
        Some(raw) => validate_push_endpoint(raw, "notifications.unregister_endpoint")?,
    };
    let foreground = match obj.get("foreground") {
        None | Some(Value::Null) => NotificationsForeground::Banner,
        Some(Value::String(s)) => NotificationsForeground::parse(s).ok_or_else(|| {
            format!("`notifications.foreground` must be \"banner\" or \"action\", not {s:?}")
        })?,
        Some(other) => {
            return Err(format!(
                "`notifications.foreground` must be \"banner\" or \"action\", not {other}"
            ))
        }
    };
    let android = parse_android_policy(obj.get("android"))?;
    let web = parse_web_policy(obj.get("web"))?;
    if !enabled {
        return Ok(NotificationsPolicy::default());
    }
    Ok(NotificationsPolicy {
        enabled: true,
        register_endpoint,
        unregister_endpoint,
        foreground,
        android,
        web,
    })
}

fn validate_push_endpoint(raw: &Value, key_name: &str) -> Result<String, String> {
    let Some(s) = raw.as_str() else {
        return Err(format!(
            "`{key_name}` must be a non-empty URL path or https:// URL, not {raw}"
        ));
    };
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.contains(['#', '\\', ' '])
        || trimmed.chars().any(|c| (c as u32) < 0x20 || c == '\x7f')
    {
        return Err(format!(
            "`{key_name}` must be a `/` path or `https://` URL without fragments or spaces (got {s:?})"
        ));
    }
    let path_part = if trimmed.starts_with('/') {
        if trimmed.starts_with("//") {
            return Err(format!("`{key_name}` cannot be a protocol-relative `//` URL (got {s:?})"));
        }
        trimmed
    } else if let Some(origin) = endpoint_origin(trimmed) {
        if !is_valid_origin(origin) {
            return Err(format!(
                "`{key_name}` origin {origin:?} must be `https://host[:port]` (or `http://localhost[:port]` for local development)"
            ));
        }
        let rest = &trimmed[origin.len()..];
        if !rest.starts_with('/') {
            return Err(format!("`{key_name}` must include a `/` path on {origin:?} (got {s:?})"));
        }
        rest
    } else {
        return Err(format!(
            "`{key_name}` must start with `/` or `https://` (or `http://localhost[:port]/`), got {s:?}"
        ));
    };

    let clean_path = path_part.split('?').next().unwrap_or(path_part);
    if (clean_path == "/_aether" || clean_path.starts_with("/_aether/"))
        && !clean_path.starts_with("/_aether/api/v1/")
    {
        return Err(format!(
            "`{key_name}` under `/_aether/` must use a versioned `/_aether/api/v1/...` path \
             (unversioned `/_aether/` endpoints are dev-mode only and blocked in production; got {s:?})"
        ));
    }
    Ok(trimmed.to_string())
}

fn endpoint_origin(url: &str) -> Option<&str> {
    let scheme_len = ["https://", "http://"]
        .iter()
        .find(|prefix| url.starts_with(**prefix))
        .map(|prefix| prefix.len())?;
    match url[scheme_len..].find(['/', '?', '#']) {
        Some(idx) => Some(&url[..scheme_len + idx]),
        None => Some(url),
    }
}

fn parse_android_policy(val: Option<&Value>) -> Result<AndroidNotificationsPolicy, String> {
    let Some(val) = val else {
        return Ok(AndroidNotificationsPolicy {
            transport: DEFAULT_ANDROID_PUSH_TRANSPORT.to_string(),
            channels: Vec::new(),
        });
    };
    if val.is_null() {
        return Ok(AndroidNotificationsPolicy {
            transport: DEFAULT_ANDROID_PUSH_TRANSPORT.to_string(),
            channels: Vec::new(),
        });
    }
    let obj =
        val.as_object().ok_or_else(|| "`notifications.android` must be an object".to_string())?;
    if let Some(unknown) = obj.keys().find(|k| !ANDROID_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`notifications.android.{unknown}` is not a valid setting; expected `transport` or `channels`"
        ));
    }
    let transport = match obj.get("transport") {
        None | Some(Value::Null) => DEFAULT_ANDROID_PUSH_TRANSPORT.to_string(),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty()
                || t.len() > 64
                || !t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                return Err(format!(
                    "`notifications.android.transport` must be a non-empty transport identifier such as \"fcm\", not {s:?}"
                ));
            }
            t.to_string()
        }
        Some(other) => {
            return Err(format!("`notifications.android.transport` must be a string, not {other}"))
        }
    };
    let mut channels = Vec::new();
    match obj.get("channels") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for item in items {
                let ch_obj = item.as_object().ok_or_else(|| {
                    format!("`notifications.android.channels` entries must be objects, not {item}")
                })?;
                if let Some(unknown) = ch_obj.keys().find(|k| !CHANNEL_KEYS.contains(&k.as_str())) {
                    return Err(format!(
                        "`notifications.android.channels.{unknown}` is not a valid channel field; expected `id`, `name`, `importance`, or `description`"
                    ));
                }
                let id = ch_obj
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| {
                        !s.is_empty()
                            && s.len() <= 64
                            && !s.chars().any(|c| (c as u32) < 0x20 || c == '\x7f')
                    })
                    .ok_or_else(|| {
                        "`notifications.android.channels[].id` must be a non-empty string (<= 64 chars)"
                            .to_string()
                    })?
                    .to_string();
                if channels.iter().any(|existing: &NotificationChannelPolicy| existing.id == id) {
                    return Err(format!(
                        "`notifications.android.channels` has duplicate channel id {id:?}"
                    ));
                }
                let name = ch_obj
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        format!(
                            "`notifications.android.channels[{id:?}].name` must be a non-empty string"
                        )
                    })?
                    .to_string();
                let importance = match ch_obj.get("importance") {
                    None | Some(Value::Null) => NotificationChannelImportance::Default,
                    Some(Value::String(s)) => NotificationChannelImportance::parse(s).ok_or_else(
                        || {
                            format!(
                                "`notifications.android.channels[{id:?}].importance` must be \"min\", \"low\", \"default\", or \"high\", not {s:?}"
                            )
                        },
                    )?,
                    Some(other) => {
                        return Err(format!(
                            "`notifications.android.channels[{id:?}].importance` must be a string, not {other}"
                        ))
                    }
                };
                let description = match ch_obj.get("description") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(s)) => s.trim().to_string(),
                    Some(other) => {
                        return Err(format!(
                            "`notifications.android.channels[{id:?}].description` must be a string, not {other}"
                        ))
                    }
                };
                channels.push(NotificationChannelPolicy { id, name, importance, description });
            }
        }
        Some(other) => {
            return Err(format!(
                "`notifications.android.channels` must be a list of channel objects, not {other}"
            ))
        }
    }
    Ok(AndroidNotificationsPolicy { transport, channels })
}

fn parse_web_policy(val: Option<&Value>) -> Result<WebNotificationsPolicy, String> {
    let Some(val) = val else {
        return Ok(WebNotificationsPolicy::default());
    };
    if val.is_null() {
        return Ok(WebNotificationsPolicy::default());
    }
    let obj = val.as_object().ok_or_else(|| "`notifications.web` must be an object".to_string())?;
    if let Some(unknown) = obj.keys().find(|k| !WEB_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`notifications.web.{unknown}` is not a valid setting; expected `vapid_public_key`"
        ));
    }
    let vapid_public_key = match obj.get("vapid_public_key") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => {
            let key = s.trim();
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
            {
                return Err(format!(
                    "`notifications.web.vapid_public_key` must be a non-empty base64url-encoded public key, not {s:?}"
                ));
            }
            key.trim_end_matches('=').to_string()
        }
        Some(other) => {
            return Err(format!(
                "`notifications.web.vapid_public_key` must be a string, not {other}"
            ))
        }
    };
    Ok(WebNotificationsPolicy { vapid_public_key })
}

// =========================================================================
// Payload parsing, route validation, and tap-routing conformance primitives
// =========================================================================

/// Parsed `aether` push notification payload (`STATE_SEMANTICS.md` §25).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationPayload {
    /// Optional notification identifier (`aether.id`), used to ignore duplicate taps.
    pub id: String,
    /// Raw route string from `aether.route` (empty if omitted).
    pub route: String,
    /// Query parameters from `aether.params` (coerced to strings, sorted by key).
    pub params: BTreeMap<String, String>,
    /// Optional Android notification channel id (`aether.channel`).
    pub channel: String,
    /// Optional notification title (from standard platform fields or envelope).
    pub title: String,
    /// Optional notification body (from standard platform fields or envelope).
    pub body: String,
}

impl NotificationPayload {
    /// Parses a push payload JSON string. Accepts:
    /// 1. Standard envelope: `{"title": "..", "body": "..", "aether": { "route": .., "params": ..,
    ///    "channel": .., "id": .. }}`
    /// 2. FCM stringified data map: `{"aether": "{\"route\":\"/watch\",...}"}`
    /// 3. Direct inner `aether` object: `{"route": "/watch", "params": {"v": "abc123"}, "id":
    ///    "n_1"}`
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let val: Value =
            serde_json::from_str(raw).map_err(|e| format!("invalid notification JSON: {e}"))?;
        Self::from_json_value(&val)
    }

    /// Parses a push payload from a [`serde_json::Value`].
    pub fn from_json_value(val: &Value) -> Result<Self, String> {
        let obj = val
            .as_object()
            .ok_or_else(|| "notification payload must be a JSON object".to_string())?;

        // Extract inner `aether` object (or JSON-encoded string in FCM `data` maps),
        // or treat `obj` itself as the `aether` payload when `"aether"` is absent.
        let owned_inner: Value;
        let aether_obj = match obj.get("aether") {
            Some(Value::Object(inner)) => inner,
            Some(Value::String(encoded)) => {
                owned_inner = serde_json::from_str(encoded)
                    .map_err(|e| format!("invalid stringified `aether` JSON: {e}"))?;
                owned_inner.as_object().ok_or_else(|| {
                    "stringified `aether` field must decode to a JSON object".to_string()
                })?
            }
            Some(Value::Null) | None => obj,
            Some(_) => return Err("`aether` field must be an object or JSON string".to_string()),
        };

        let id = scalar_string_field(aether_obj.get("id"))?;
        let route = scalar_string_field(aether_obj.get("route"))?;
        let channel = scalar_string_field(aether_obj.get("channel"))?;

        let mut params = BTreeMap::new();
        match aether_obj.get("params") {
            None | Some(Value::Null) => {}
            Some(Value::Object(map)) => {
                for (k, v) in map {
                    let key = k.trim();
                    if key.is_empty() {
                        continue;
                    }
                    match v {
                        Value::Null => {}
                        Value::String(s) => {
                            params.insert(key.to_string(), s.clone());
                        }
                        Value::Bool(b) => {
                            params.insert(key.to_string(), b.to_string());
                        }
                        Value::Number(n) => {
                            params.insert(key.to_string(), n.to_string());
                        }
                        _ => {
                            return Err(format!(
                                "`aether.params.{key}` must be a string, number, boolean, or null"
                            ));
                        }
                    }
                }
            }
            Some(Value::String(encoded)) if encoded.trim().is_empty() => {}
            Some(_) => return Err("`aether.params` must be a JSON object".to_string()),
        }

        let (aps_title, aps_body) = extract_aps_alert(obj.get("aps"));
        let title = first_non_empty(&[
            obj.get("title").and_then(Value::as_str),
            aps_title.as_deref(),
            aether_obj.get("title").and_then(Value::as_str),
        ]);
        let body = first_non_empty(&[
            obj.get("body").and_then(Value::as_str),
            aps_body.as_deref(),
            aether_obj.get("body").and_then(Value::as_str),
        ]);

        Ok(Self { id, route, params, channel, title, body })
    }
}

fn scalar_string_field(val: Option<&Value>) -> Result<String, String> {
    match val {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.trim().to_string()),
        Some(_) => Err("expected string field in `aether` payload".to_string()),
    }
}

fn extract_aps_alert(aps: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some(alert) = aps.and_then(Value::as_object).and_then(|o| o.get("alert")) else {
        return (None, None);
    };
    match alert {
        Value::String(body) => (None, Some(body.clone())),
        Value::Object(map) => (
            map.get("title").and_then(Value::as_str).map(str::to_string),
            map.get("body").and_then(Value::as_str).map(str::to_string),
        ),
        _ => (None, None),
    }
}

fn first_non_empty(candidates: &[Option<&str>]) -> String {
    for candidate in candidates.iter().flatten() {
        if !candidate.is_empty() {
            return (*candidate).to_string();
        }
    }
    String::new()
}

/// Canonical navigation target resolved from a notification payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedNotificationRoute {
    /// Canonical route path (e.g. `"/"` or `"/watch"`).
    pub route: String,
    /// Merged query parameters sorted by key.
    pub params: BTreeMap<String, String>,
    /// Combined route + encoded query string ready for `Router.navigate` / cold-start boot
    /// (e.g. `"/watch?v=abc123"`).
    pub full_route: String,
}

/// Outcome of evaluating a notification tap (`STATE_SEMANTICS.md` §25 rule 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationTapDecision {
    /// Cold start: open `target.full_route` as the initial route instead of `default_route`.
    ColdStartInitialRoute(ResolvedNotificationRoute),
    /// Warm tap: run `NAVIGATE` to `target.full_route` on the active stack.
    WarmNavigate(ResolvedNotificationRoute),
    /// Duplicate tap on an already-handled notification `id`: ignored.
    IgnoredDuplicate,
    /// Route is empty, malformed, external, or outside the app's route table: ignored.
    IgnoredRoute,
}

/// Validates `payload.route` + `payload.params` against `allowed_routes` (the app's own route
/// table). Returns `None` if `route` is empty, does not start with `/`, carries a `#` fragment,
/// fails [`route_trust_key`] canonicalization, or does not match any route in `allowed_routes`.
pub fn resolve_notification_route(
    payload: &NotificationPayload,
    allowed_routes: &[String],
) -> Option<ResolvedNotificationRoute> {
    let raw = payload.route.trim();
    if raw.is_empty() || !raw.starts_with('/') || raw.starts_with("//") || raw.contains('#') {
        return None;
    }
    let (raw_path, raw_query) = match raw.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw, None),
    };
    let candidate_key = route_trust_key(raw_path)?;
    if !is_app_route_allowed(&candidate_key, allowed_routes) {
        return None;
    }

    let mut merged_params = BTreeMap::new();
    if let Some(q) = raw_query {
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let dk = percent_decode_query_component(k)?;
            let dv = percent_decode_query_component(v)?;
            if !dk.is_empty() {
                merged_params.insert(dk, dv);
            }
        }
    }
    for (k, v) in &payload.params {
        if !k.is_empty() {
            merged_params.insert(k.clone(), v.clone());
        }
    }

    let route = if candidate_key == "index" && raw_path == "/" {
        "/".to_string()
    } else if candidate_key == "index" {
        // Normalize `/index` to `/` if `/` is canonical, or preserve `/index` only when needed;
        // `/` is Aether's universal root route path across Web, Android, and iOS.
        "/".to_string()
    } else {
        format!("/{candidate_key}")
    };

    let full_route = if merged_params.is_empty() {
        route.clone()
    } else {
        let encoded_pairs: Vec<String> = merged_params
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    percent_encode_query_component(k),
                    percent_encode_query_component(v)
                )
            })
            .collect();
        format!("{route}?{}", encoded_pairs.join("&"))
    };

    Some(ResolvedNotificationRoute { route, params: merged_params, full_route })
}

/// Checks whether canonical `candidate_key` (e.g. `"index"`, `"watch"`, `"channel/abc"`) belongs
/// to `allowed_routes` (exact route, wildcard `docs/*`, dynamic segment `[id]` / `:id`, or
/// catch-all `[...slug]` / `[[...slug]]`). Never allows bare `*` unless explicitly present.
pub fn is_app_route_allowed(candidate_key: &str, allowed_routes: &[String]) -> bool {
    if candidate_key.is_empty() || allowed_routes.is_empty() {
        return false;
    }
    let cand_segs: Vec<&str> = candidate_key.split('/').filter(|s| !s.is_empty()).collect();
    for raw_pattern in allowed_routes {
        let pat = raw_pattern.trim();
        if pat.is_empty() {
            continue;
        }
        if pat.contains('*') && pat != "*" && pat != "/*" {
            if route_pattern_matches(candidate_key, pat) {
                return true;
            }
            continue;
        }
        if !pat.contains('[') && !pat.contains(':') {
            if let Some(pat_key) = route_trust_key(pat) {
                if pat_key == candidate_key {
                    return true;
                }
            }
            continue;
        }
        // Parameterized route pattern (e.g. `/channel/[id]`, `/watch/:v`, `/docs/[...slug]`).
        let mut clean = pat.trim_matches('/');
        for ext in crate::route::ROUTE_EXTENSIONS {
            if let Some(stripped) = clean.strip_suffix(ext) {
                clean = stripped;
                break;
            }
        }
        let mut pat_segs: Vec<&str> = clean.split('/').filter(|s| !s.is_empty()).collect();
        if pat_segs.len() > 1 && pat_segs.last() == Some(&"index") {
            // Also check without trailing `/index` for folder index dynamic routes.
            if dynamic_segments_match(&pat_segs[..pat_segs.len() - 1], &cand_segs) {
                return true;
            }
        }
        if pat_segs.is_empty() {
            pat_segs.push("index");
        }
        if dynamic_segments_match(&pat_segs, &cand_segs) {
            return true;
        }
    }
    false
}

fn dynamic_segments_match(pat_segs: &[&str], cand_segs: &[&str]) -> bool {
    let mut pi = 0;
    let mut ci = 0;
    while pi < pat_segs.len() {
        let p = pat_segs[pi];
        if p.starts_with("[[...") && p.ends_with("]]") {
            // Optional catch-all matches 0 or more trailing segments.
            return pi + 1 == pat_segs.len();
        }
        if p.starts_with("[...") && p.ends_with(']') {
            // Required catch-all matches 1 or more trailing segments.
            return pi + 1 == pat_segs.len() && ci < cand_segs.len();
        }
        if ci >= cand_segs.len() {
            return false;
        }
        let is_single_param =
            (p.starts_with('[') && p.ends_with(']') && p.len() > 2) || p.starts_with(':');
        if !is_single_param && p != cand_segs[ci] {
            return false;
        }
        pi += 1;
        ci += 1;
    }
    ci == cand_segs.len()
}

fn percent_encode_query_component(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn percent_decode_query_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                let hi = (*bytes.get(i + 1)? as char).to_digit(16)?;
                let lo = (*bytes.get(i + 2)? as char).to_digit(16)?;
                out.push(((hi << 4) | lo) as u8);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Bounded FIFO tracker that suppresses duplicate notification taps with the same non-empty `id`.
#[derive(Clone, Debug, Default)]
pub struct NotificationTapDeduper {
    seen_ids: VecDeque<String>,
}

impl NotificationTapDeduper {
    pub fn new() -> Self {
        Self { seen_ids: VecDeque::new() }
    }

    /// Evaluates a notification tap (`cold_start == true` on app launch, `false` when warm)
    /// against `allowed_routes` and records `payload.id` when accepted so subsequent taps on
    /// the same `id` return [`NotificationTapDecision::IgnoredDuplicate`].
    pub fn evaluate_tap(
        &mut self,
        payload: &NotificationPayload,
        allowed_routes: &[String],
        cold_start: bool,
    ) -> NotificationTapDecision {
        let id = payload.id.trim();
        if !id.is_empty() && self.seen_ids.iter().any(|seen| seen == id) {
            return NotificationTapDecision::IgnoredDuplicate;
        }
        let Some(target) = resolve_notification_route(payload, allowed_routes) else {
            return NotificationTapDecision::IgnoredRoute;
        };
        if !id.is_empty() {
            if self.seen_ids.len() >= MAX_TRACKED_NOTIFICATION_IDS {
                self.seen_ids.pop_front();
            }
            self.seen_ids.push_back(id.to_string());
        }
        if cold_start {
            NotificationTapDecision::ColdStartInitialRoute(target)
        } else {
            NotificationTapDecision::WarmNavigate(target)
        }
    }

    /// Clears tracked notification IDs.
    pub fn clear(&mut self) {
        self.seen_ids.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn absent_or_false_notifications_is_disabled() {
        for cfg in [
            json!({}),
            json!({ "notifications": null }),
            json!({ "notifications": false }),
            json!({ "notifications": { "enabled": false, "foreground": "action" } }),
        ] {
            let p = NotificationsPolicy::from_app_config(&cfg).expect("valid config");
            assert!(!p.is_enabled());
            assert_eq!(p, NotificationsPolicy::default());
            assert_eq!(NotificationsPolicy::page_json_for_app_config(&cfg), None);
        }
    }

    #[test]
    fn convention_over_config_uses_v1_push_endpoints() {
        for cfg in [json!({ "notifications": true }), json!({ "notifications": {} })] {
            let p = NotificationsPolicy::from_app_config(&cfg).expect("valid config");
            assert!(p.is_enabled());
            assert_eq!(p.register_endpoint, "/_aether/api/v1/push/register");
            assert_eq!(p.unregister_endpoint, "/_aether/api/v1/push/unregister");
            assert_eq!(p.foreground, NotificationsForeground::Banner);
            assert_eq!(p.android.transport, "fcm");
            assert!(p.android.channels.is_empty());
            assert!(p.auth_origins().is_empty());
        }
    }

    #[test]
    fn custom_endpoints_channels_and_vapid_parse_and_expose_origins() {
        let cfg = json!({
            "notifications": {
                "register_endpoint": "https://Push.Example.com/v1/tokens/register",
                "unregister_endpoint": "https://push.example.com/v1/tokens/unregister",
                "foreground": "action",
                "android": {
                    "transport": "fcm",
                    "channels": [
                        {
                            "id": "uploads",
                            "name": "New uploads",
                            "importance": "high",
                            "description": "Creator upload alerts"
                        }
                    ]
                },
                "web": {
                    "vapid_public_key": "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U="
                }
            }
        });
        let p = NotificationsPolicy::from_app_config(&cfg).expect("valid config");
        assert!(p.is_enabled());
        assert_eq!(p.foreground, NotificationsForeground::Action);
        assert_eq!(p.auth_origins(), vec!["https://push.example.com".to_string()]);
        assert_eq!(p.android.channels.len(), 1);
        assert_eq!(p.android.channels[0].id, "uploads");
        assert_eq!(p.android.channels[0].importance, NotificationChannelImportance::High);
        assert!(!p.web.vapid_public_key.ends_with('='));

        let page: Value = serde_json::from_str(
            &NotificationsPolicy::page_json_for_app_config_with_routes(
                &cfg,
                &["index".to_string(), "watch".to_string()],
            )
            .expect("page json"),
        )
        .expect("valid json");
        assert_eq!(page["foreground"], "action");
        assert_eq!(page["routes"], json!(["index", "watch"]));
    }

    #[test]
    fn rejects_unversioned_aether_endpoints_and_malformed_fields() {
        for (cfg, expected_err) in [
            (
                json!({ "notifications": { "register_endpoint": "/_aether/api/push/register" } }),
                "/_aether/api/v1/",
            ),
            (
                json!({ "notifications": { "unregister_endpoint": "/_aether/api/dev/push" } }),
                "/_aether/api/v1/",
            ),
            (
                json!({ "notifications": { "register_endpoint": "http://evil.example/push" } }),
                "notifications.register_endpoint",
            ),
            (
                json!({ "notifications": { "register_endpoint": "//evil.example/push" } }),
                "notifications.register_endpoint",
            ),
            (json!({ "notifications": { "foreground": "toast" } }), "notifications.foreground"),
            (json!({ "notifications": { "unknown_key": true } }), "notifications.unknown_key"),
            (
                json!({ "notifications": { "android": { "channels": [
                    { "id": "dup", "name": "A" },
                    { "id": "dup", "name": "B" }
                ] } } }),
                "duplicate channel id",
            ),
            (
                json!({ "notifications": { "web": { "vapid_public_key": "not valid key!" } } }),
                "vapid_public_key",
            ),
        ] {
            let err = NotificationsPolicy::from_app_config(&cfg).unwrap_err();
            assert!(err.contains(expected_err), "{cfg}: {err}");
        }
    }

    #[test]
    fn tap_routing_validates_routes_merges_params_and_ignores_duplicates() {
        let routes = vec![
            "index".to_string(),
            "watch".to_string(),
            "channel/[id]".to_string(),
            "docs/*".to_string(),
        ];
        let mut deduper = NotificationTapDeduper::new();

        // Cold start -> initial route
        let p1 = NotificationPayload::from_json_str(
            r#"{"aether":{"route":"/watch","params":{"v":"abc123","t":42},"channel":"uploads","id":"n_123"}}"#,
        )
        .unwrap();
        assert_eq!(
            deduper.evaluate_tap(&p1, &routes, true),
            NotificationTapDecision::ColdStartInitialRoute(ResolvedNotificationRoute {
                route: "/watch".to_string(),
                params: BTreeMap::from([
                    ("t".to_string(), "42".to_string()),
                    ("v".to_string(), "abc123".to_string()),
                ]),
                full_route: "/watch?t=42&v=abc123".to_string(),
            })
        );

        // Duplicate tap on same notification id -> ignored
        assert_eq!(
            deduper.evaluate_tap(&p1, &routes, false),
            NotificationTapDecision::IgnoredDuplicate
        );

        // Warm tap on parameterized route via stringified FCM data map
        let p2 = NotificationPayload::from_json_str(
            r#"{"aether":"{\"route\":\"/channel/creator_7\",\"id\":\"n_124\"}"}"#,
        )
        .unwrap();
        assert_eq!(
            deduper.evaluate_tap(&p2, &routes, false),
            NotificationTapDecision::WarmNavigate(ResolvedNotificationRoute {
                route: "/channel/creator_7".to_string(),
                params: BTreeMap::new(),
                full_route: "/channel/creator_7".to_string(),
            })
        );

        // Foreign / unknown / external routes -> ignored
        for bad in [
            r#"{"aether":{"route":"/admin/secret","id":"n_200"}}"#,
            r#"{"aether":{"route":"https://evil.example/watch","id":"n_201"}}"#,
            r#"{"aether":{"route":"//evil.example/watch","id":"n_202"}}"#,
            r#"{"aether":{"route":"/watch/../admin","id":"n_203"}}"#,
        ] {
            let parsed = NotificationPayload::from_json_str(bad).unwrap();
            assert_eq!(
                deduper.evaluate_tap(&parsed, &routes, false),
                NotificationTapDecision::IgnoredRoute,
                "{bad}"
            );
        }
    }
}
