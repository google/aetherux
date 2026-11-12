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

//! Server push notification token storage and multi-transport sender (`FCM HTTP v1`, `APNs`,
//! and `Web Push` with VAPID + RFC 8291 `aes128gcm` payload encryption).

use aes_gcm::{aead::Aead, Aes128Gcm, Key, KeyInit, Nonce};
use aether_common::route::route_trust_key;
pub use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as Base64Engine,
};
pub use p256::{
    ecdh::diffie_hellman,
    ecdsa::{signature::Signer, Signature, SigningKey, VerifyingKey},
    pkcs8::DecodePrivateKey,
    PublicKey, Sec1Point, SecretKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default Android notification channel ID when `channel` is omitted.
pub const DEFAULT_NOTIFICATION_CHANNEL_ID: &str = "default";
/// Maximum serialized byte length for a registered push token or Web Push subscription JSON.
pub const MAX_NOTIFICATION_TOKEN_BYTES: usize = 8192;

/// Validates that a notification route starts with `/`, is not protocol-relative (`//`),
/// contains no `#` fragment or control characters, and has a valid canonical route trust key.
pub fn validate_notification_route(route: &str) -> bool {
    let trimmed = route.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with('/')
        || trimmed.starts_with("//")
        || trimmed.contains('#')
        || trimmed.chars().any(char::is_control)
    {
        return false;
    }
    let path_only = trimmed.split_once('?').map_or(trimmed, |(p, _)| p);
    route_trust_key(path_only).is_some()
}

/// Default FCM HTTP v1 API origin.
pub const DEFAULT_FCM_API_BASE: &str = "https://fcm.googleapis.com";
/// Default production APNs HTTP/2 API origin.
pub const DEFAULT_APNS_PROD_BASE: &str = "https://api.push.apple.com";
/// Default sandbox/development APNs HTTP/2 API origin.
pub const DEFAULT_APNS_SANDBOX_BASE: &str = "https://api.sandbox.push.apple.com";
/// Default Web Push `TTL` header value in seconds (24 hours).
pub const DEFAULT_WEB_PUSH_TTL_SECONDS: u32 = 86_400;

/// Wire payload posted by Android, iOS, and Web runtimes to
/// `POST /_aether/api/v1/push/register` and `POST /_aether/api/v1/push/unregister`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushRegistrationPayload {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub locale: String,
    pub platform: String,
    pub token: String,
    pub transport: String,
}

impl PushRegistrationPayload {
    /// Validates and normalizes a client registration/unregistration request body.
    pub fn validate(&self) -> Result<Self, String> {
        let platform = self.platform.trim().to_ascii_lowercase();
        if !matches!(platform.as_str(), "android" | "ios" | "web") {
            return Err(format!(
                "platform must be one of \"android\", \"ios\", or \"web\" (got {:?})",
                self.platform
            ));
        }

        let transport = self.transport.trim().to_ascii_lowercase();
        if transport.is_empty()
            || !transport.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err(format!(
                "transport must be a non-empty ASCII identifier (got {:?})",
                self.transport
            ));
        }

        let token = self.token.trim().to_string();
        if token.is_empty() {
            return Err("token must be a non-empty string".to_string());
        }
        if token.len() > MAX_NOTIFICATION_TOKEN_BYTES {
            return Err(format!(
                "token exceeds maximum length of {MAX_NOTIFICATION_TOKEN_BYTES} bytes"
            ));
        }

        if transport == "web_push" {
            let sub: WebPushSubscription = serde_json::from_str(&token).map_err(|e| {
                format!("web_push token must be a serialized PushSubscription JSON object: {e}")
            })?;
            sub.validate()?;
        }

        Ok(Self {
            app_version: self.app_version.trim().to_string(),
            locale: self.locale.trim().to_string(),
            platform,
            token,
            transport,
        })
    }
}

/// Stored device push token record in a [`PushTokenStore`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushTokenRecord {
    pub principal_id: Option<String>,
    pub platform: String,
    pub token: String,
    pub transport: String,
    pub app_version: String,
    pub locale: String,
    pub updated_at_ms: u64,
}

impl PushTokenRecord {
    pub fn from_payload(
        principal_id: Option<String>,
        payload: PushRegistrationPayload,
        updated_at_ms: u64,
    ) -> Self {
        Self {
            principal_id: principal_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            platform: payload.platform,
            token: payload.token,
            transport: payload.transport,
            app_version: payload.app_version,
            locale: payload.locale,
            updated_at_ms,
        }
    }
}

/// Error returned by a [`PushTokenStore`] implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushStoreError(pub String);

impl PushStoreError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl std::fmt::Display for PushStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PushStoreError {}

/// Pluggable storage trait for device push tokens.
pub trait PushTokenStore: Send + Sync + 'static {
    /// Inserts or updates a device token registration.
    ///
    /// A physical device token `(platform, token, transport)` belongs to at most one active
    /// principal at a time; implementations should evict any prior binding of the same
    /// `(platform, token, transport)` under a different `principal_id`.
    fn upsert(&self, record: PushTokenRecord) -> Result<(), PushStoreError>;

    /// Removes a device token registration.
    ///
    /// When `principal_id` is `Some(id)`, removes the token bound to `id` (or an anonymous
    /// registration for the same device token). When `principal_id` is `None` (e.g. sign-out
    /// unregistration after local credentials were cleared), removes any registration matching
    /// `(platform, token, transport)`.
    fn remove(
        &self,
        principal_id: Option<&str>,
        platform: &str,
        token: &str,
        transport: &str,
    ) -> Result<bool, PushStoreError>;

    /// Lists all active token registrations for `principal_id` (`None` lists anonymous tokens).
    fn list_for_principal(
        &self,
        principal_id: Option<&str>,
    ) -> Result<Vec<PushTokenRecord>, PushStoreError>;

    /// Lists all active token registrations across all principals.
    fn list_all(&self) -> Result<Vec<PushTokenRecord>, PushStoreError>;
}

type TokenKey = (Option<String>, String, String, String);

/// Default thread-safe in-memory [`PushTokenStore`] keyed by
/// `(principal_id, platform, token, transport)`.
#[derive(Debug, Default)]
pub struct InMemoryPushTokenStore {
    records: RwLock<BTreeMap<TokenKey, PushTokenRecord>>,
}

impl InMemoryPushTokenStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PushTokenStore for InMemoryPushTokenStore {
    fn upsert(&self, record: PushTokenRecord) -> Result<(), PushStoreError> {
        let mut guard = self
            .records
            .write()
            .map_err(|_| PushStoreError::new("push token store lock poisoned"))?;
        // Ensure a single physical device token is never bound to two principals simultaneously.
        guard.retain(|(_, plat, tok, trans), _| {
            !(plat == &record.platform && tok == &record.token && trans == &record.transport)
        });
        let key = (
            record.principal_id.clone(),
            record.platform.clone(),
            record.token.clone(),
            record.transport.clone(),
        );
        guard.insert(key, record);
        Ok(())
    }

    fn remove(
        &self,
        principal_id: Option<&str>,
        platform: &str,
        token: &str,
        transport: &str,
    ) -> Result<bool, PushStoreError> {
        let mut guard = self
            .records
            .write()
            .map_err(|_| PushStoreError::new("push token store lock poisoned"))?;
        let norm_principal = principal_id.map(str::trim).filter(|s| !s.is_empty());
        let before = guard.len();
        guard.retain(|(prin, plat, tok, trans), _| {
            if plat != platform || tok != token || trans != transport {
                return true;
            }
            match norm_principal {
                Some(target) => prin.as_deref() != Some(target) && prin.is_some(),
                None => false,
            }
        });
        Ok(guard.len() < before)
    }

    fn list_for_principal(
        &self,
        principal_id: Option<&str>,
    ) -> Result<Vec<PushTokenRecord>, PushStoreError> {
        let guard = self
            .records
            .read()
            .map_err(|_| PushStoreError::new("push token store lock poisoned"))?;
        let norm_principal = principal_id.map(str::trim).filter(|s| !s.is_empty());
        Ok(guard
            .values()
            .filter(|r| r.principal_id.as_deref() == norm_principal)
            .cloned()
            .collect())
    }

    fn list_all(&self) -> Result<Vec<PushTokenRecord>, PushStoreError> {
        let guard = self
            .records
            .read()
            .map_err(|_| PushStoreError::new("push token store lock poisoned"))?;
        Ok(guard.values().cloned().collect())
    }
}

/// The `{ "aether": { "id", "route", "params", "channel" } }` deep-link tap envelope
/// understood by Android, iOS, and Web push handlers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AetherTapEnvelope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub route: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

/// High-level push notification message that can be formatted and dispatched across
/// FCM HTTP v1 (Android), APNs (iOS), and Web Push (VAPID).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushMessage {
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    pub route: String,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    pub channel: Option<String>,
}

impl PushMessage {
    pub fn new(
        title: impl Into<String>,
        body: impl Into<String>,
        route: impl Into<String>,
    ) -> Self {
        Self {
            id: None,
            title: title.into(),
            body: body.into(),
            route: route.into(),
            params: BTreeMap::new(),
            channel: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        let s = id.into().trim().to_string();
        self.id = (!s.is_empty()).then_some(s);
        self
    }

    pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }

    pub fn with_params<I, K, V>(mut self, iter: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        for (k, v) in iter {
            self.params.insert(k.into(), v.into());
        }
        self
    }

    pub fn with_channel(mut self, channel: impl Into<String>) -> Self {
        let s = channel.into().trim().to_string();
        self.channel = (!s.is_empty()).then_some(s);
        self
    }

    /// Validates the message's target route before building a provider request.
    pub fn validate(&self) -> Result<(), PushSendError> {
        if !validate_notification_route(&self.route) {
            return Err(PushSendError::InvalidMessage(format!(
                "invalid notification route {:?}: must start with '/', not '//', and contain no '#' or control characters",
                self.route
            )));
        }
        Ok(())
    }

    /// Returns the canonical `AetherTapEnvelope` embedded under `"aether"` in every transport.
    pub fn tap_envelope(&self) -> AetherTapEnvelope {
        AetherTapEnvelope {
            id: self.id.clone(),
            route: self.route.clone(),
            params: self.params.clone(),
            channel: self.channel.clone(),
        }
    }
}

/// Outbound HTTP request built for a push provider (FCM, APNs, or Web Push endpoint).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPushRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl PreparedPushRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Error returned when building or dispatching a push notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushSendError {
    InvalidMessage(String),
    InvalidToken(String),
    CryptoError(String),
    MissingTransportConfig(String),
    HttpError { status: Option<u16>, message: String },
}

impl std::fmt::Display for PushSendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMessage(m) => write!(f, "invalid push message: {m}"),
            Self::InvalidToken(m) => write!(f, "invalid push token: {m}"),
            Self::CryptoError(m) => write!(f, "push crypto error: {m}"),
            Self::MissingTransportConfig(t) => {
                write!(f, "no sender configuration registered for push transport '{t}'")
            }
            Self::HttpError { status: Some(code), message } => {
                write!(f, "push provider HTTP {code}: {message}")
            }
            Self::HttpError { status: None, message } => {
                write!(f, "push provider transport error: {message}")
            }
        }
    }
}

impl std::error::Error for PushSendError {}

// ============================================================================
// 1. FCM HTTP v1 (Android)
// ============================================================================

/// Configuration for sending Android push notifications via FCM HTTP v1.
#[derive(Clone, Debug)]
pub struct FcmConfig {
    pub project_id: String,
    pub access_token: String,
    pub endpoint_base: Option<String>,
}

impl FcmConfig {
    pub fn new(project_id: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            project_id: project_id.into(),
            access_token: access_token.into(),
            endpoint_base: None,
        }
    }

    pub fn with_endpoint_base(mut self, base: impl Into<String>) -> Self {
        self.endpoint_base = Some(base.into());
        self
    }
}

/// Builds an FCM HTTP v1 `POST /v1/projects/{project_id}/messages:send` request.
pub fn build_fcm_v1_request(
    config: &FcmConfig,
    device_token: &str,
    message: &PushMessage,
) -> Result<PreparedPushRequest, PushSendError> {
    message.validate()?;
    let token = device_token.trim();
    if token.is_empty() {
        return Err(PushSendError::InvalidToken("FCM device token must not be empty".into()));
    }
    let project_id = config.project_id.trim();
    if project_id.is_empty() {
        return Err(PushSendError::InvalidMessage("FCM project_id must not be empty".into()));
    }
    let access_token = config.access_token.trim();
    if access_token.is_empty() {
        return Err(PushSendError::InvalidMessage("FCM access_token must not be empty".into()));
    }

    let base = config
        .endpoint_base
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_FCM_API_BASE)
        .trim_end_matches('/');
    let url = format!("{base}/v1/projects/{project_id}/messages:send");

    let channel_id = message
        .channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_NOTIFICATION_CHANNEL_ID);
    let aether_json = serde_json::to_string(&message.tap_envelope())
        .map_err(|e| PushSendError::InvalidMessage(e.to_string()))?;

    let payload = serde_json::json!({
        "message": {
            "token": token,
            "notification": {
                "title": message.title,
                "body": message.body,
            },
            "data": {
                "aether": aether_json,
            },
            "android": {
                "notification": {
                    "channel_id": channel_id,
                }
            }
        }
    });

    let body =
        serde_json::to_vec(&payload).map_err(|e| PushSendError::InvalidMessage(e.to_string()))?;

    Ok(PreparedPushRequest {
        url,
        headers: vec![
            ("authorization".to_string(), format!("Bearer {access_token}")),
            ("content-type".to_string(), "application/json; charset=utf-8".to_string()),
        ],
        body,
    })
}

// ============================================================================
// 2. APNs HTTP/2 (iOS)
// ============================================================================

/// Authentication credential for Apple Push Notification service (APNs).
#[derive(Clone, Debug)]
pub enum ApnsAuth {
    /// Pre-minted provider authentication token (`authorization: bearer <token>`).
    BearerToken(String),
    /// Apple `.p8` ES256 signing key (`key_id`, `team_id`, and PKCS#8 PEM or raw 32-byte key).
    SigningKey { key_id: String, team_id: String, private_key: String },
}

/// Configuration for sending iOS push notifications via APNs.
#[derive(Clone, Debug)]
pub struct ApnsConfig {
    /// Bundle identifier (`apns-topic`), e.g. `"com.example.app"`.
    pub topic: String,
    /// When `true`, targets `api.sandbox.push.apple.com` instead of `api.push.apple.com`.
    pub sandbox: bool,
    pub endpoint_base: Option<String>,
    pub auth: ApnsAuth,
}

impl ApnsConfig {
    pub fn new(topic: impl Into<String>, auth: ApnsAuth) -> Self {
        Self { topic: topic.into(), sandbox: false, endpoint_base: None, auth }
    }

    pub fn with_sandbox(mut self, sandbox: bool) -> Self {
        self.sandbox = sandbox;
        self
    }

    pub fn with_endpoint_base(mut self, base: impl Into<String>) -> Self {
        self.endpoint_base = Some(base.into());
        self
    }
}

/// Mints an ES256 APNs provider JWT
/// (`{"alg":"ES256","kid":key_id}.{"iss":team_id,"iat":issued_at_secs}`).
pub fn mint_apns_provider_jwt(
    key_id: &str,
    team_id: &str,
    private_key_pem_or_b64: &str,
    issued_at_secs: u64,
) -> Result<String, PushSendError> {
    let signing_key = parse_p256_signing_key(private_key_pem_or_b64)?;
    let header = serde_json::json!({
        "alg": "ES256",
        "kid": key_id.trim(),
    });
    let claims = serde_json::json!({
        "iss": team_id.trim(),
        "iat": issued_at_secs,
    });
    sign_es256_jwt(&header, &claims, &signing_key)
}

/// Builds an APNs `POST /3/device/{device_token}` request.
pub fn build_apns_request(
    config: &ApnsConfig,
    device_token: &str,
    message: &PushMessage,
) -> Result<PreparedPushRequest, PushSendError> {
    build_apns_request_at(config, device_token, message, now_epoch_secs())
}

/// Deterministic variant of [`build_apns_request`] with an explicit timestamp for JWT minting.
pub fn build_apns_request_at(
    config: &ApnsConfig,
    device_token: &str,
    message: &PushMessage,
    now_secs: u64,
) -> Result<PreparedPushRequest, PushSendError> {
    message.validate()?;
    let token = device_token.trim();
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_hexdigit() || c == '-' || c == '_') {
        return Err(PushSendError::InvalidToken(
            "APNs device token must be a non-empty hex/token string".into(),
        ));
    }
    let topic = config.topic.trim();
    if topic.is_empty() {
        return Err(PushSendError::InvalidMessage("APNs topic must not be empty".into()));
    }

    let bearer = match &config.auth {
        ApnsAuth::BearerToken(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err(PushSendError::InvalidMessage(
                    "APNs bearer token must not be empty".into(),
                ));
            }
            trimmed.to_string()
        }
        ApnsAuth::SigningKey { key_id, team_id, private_key } => {
            mint_apns_provider_jwt(key_id, team_id, private_key, now_secs)?
        }
    };

    let default_base =
        if config.sandbox { DEFAULT_APNS_SANDBOX_BASE } else { DEFAULT_APNS_PROD_BASE };
    let base = config
        .endpoint_base
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_base)
        .trim_end_matches('/');
    let url = format!("{base}/3/device/{token}");

    let mut payload = serde_json::Map::new();
    let mut aps = serde_json::Map::new();
    aps.insert(
        "alert".to_string(),
        serde_json::json!({
            "title": message.title,
            "body": message.body,
        }),
    );
    aps.insert("sound".to_string(), serde_json::Value::String("default".to_string()));
    if let Some(ch) = message.channel.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        aps.insert("thread-id".to_string(), serde_json::Value::String(ch.to_string()));
    }
    payload.insert("aps".to_string(), serde_json::Value::Object(aps));
    payload.insert(
        "aether".to_string(),
        serde_json::to_value(message.tap_envelope())
            .map_err(|e| PushSendError::InvalidMessage(e.to_string()))?,
    );

    let body = serde_json::to_vec(&serde_json::Value::Object(payload))
        .map_err(|e| PushSendError::InvalidMessage(e.to_string()))?;

    let mut headers = vec![
        ("authorization".to_string(), format!("bearer {bearer}")),
        ("apns-topic".to_string(), topic.to_string()),
        ("apns-push-type".to_string(), "alert".to_string()),
        ("content-type".to_string(), "application/json; charset=utf-8".to_string()),
    ];
    if let Some(id) = message.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        headers.push(("apns-collapse-id".to_string(), id.to_string()));
    }

    Ok(PreparedPushRequest { url, headers, body })
}

// ============================================================================
// 3. Web Push with VAPID (RFC 8292) + RFC 8291 (`aes128gcm`) Encryption
// ============================================================================

/// Serialized W3C `PushSubscription` JSON stored as `token` when `transport == "web_push"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPushSubscription {
    pub endpoint: String,
    pub keys: WebPushSubscriptionKeys,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPushSubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

impl WebPushSubscription {
    pub fn validate(&self) -> Result<(), String> {
        let ep = self.endpoint.trim();
        if !(ep.starts_with("https://")
            || ep.starts_with("http://localhost:")
            || ep.starts_with("http://localhost/")
            || ep.starts_with("http://127.0.0.1:"))
        {
            return Err(format!(
                "WebPushSubscription.endpoint must be an https:// URL (got {:?})",
                self.endpoint
            ));
        }
        let p256dh = decode_base64_flexible(&self.keys.p256dh)
            .map_err(|e| format!("invalid keys.p256dh base64: {e}"))?;
        if p256dh.len() != 65 || p256dh[0] != 0x04 {
            return Err(format!(
                "keys.p256dh must be a 65-byte uncompressed P-256 SEC1 public key (got {} bytes)",
                p256dh.len()
            ));
        }
        PublicKey::from_sec1_bytes(&p256dh)
            .map_err(|e| format!("keys.p256dh is not a valid P-256 curve point: {e}"))?;

        let auth = decode_base64_flexible(&self.keys.auth)
            .map_err(|e| format!("invalid keys.auth base64: {e}"))?;
        if auth.len() != 16 {
            return Err(format!("keys.auth must be a 16-byte secret (got {} bytes)", auth.len()));
        }
        Ok(())
    }
}

/// VAPID (RFC 8292) sender configuration for Web Push.
#[derive(Clone, Debug)]
pub struct WebPushVapidConfig {
    /// Contact URI for the application server (`"mailto:..."` or `"https://..."`).
    pub subject: String,
    /// Base64url-encoded 65-byte uncompressed P-256 public key (`k=` parameter).
    pub public_key_base64url: String,
    /// Base64url-encoded 32-byte raw P-256 private scalar or PKCS#8 PEM private key.
    pub private_key: String,
    /// `TTL` header in seconds (defaults to [`DEFAULT_WEB_PUSH_TTL_SECONDS`]).
    pub ttl_seconds: u32,
}

impl WebPushVapidConfig {
    pub fn new(
        subject: impl Into<String>,
        public_key_base64url: impl Into<String>,
        private_key: impl Into<String>,
    ) -> Self {
        Self {
            subject: subject.into(),
            public_key_base64url: public_key_base64url.into(),
            private_key: private_key.into(),
            ttl_seconds: DEFAULT_WEB_PUSH_TTL_SECONDS,
        }
    }

    pub fn with_ttl_seconds(mut self, ttl_seconds: u32) -> Self {
        self.ttl_seconds = ttl_seconds;
        self
    }
}

/// Extracts the `scheme://host[:port]` origin from an HTTP(S) URL for VAPID `aud`.
pub fn origin_from_endpoint_url(endpoint: &str) -> Result<String, PushSendError> {
    let trimmed = endpoint.trim();
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| PushSendError::InvalidToken(format!("invalid endpoint URL {trimmed:?}")))?;
    if !matches!(scheme, "https" | "http") {
        return Err(PushSendError::InvalidToken(format!("unsupported endpoint scheme {scheme:?}")));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(PushSendError::InvalidToken(format!(
            "missing host in endpoint URL {trimmed:?}"
        )));
    }
    Ok(format!("{scheme}://{authority}"))
}

/// Mints an RFC 8292 VAPID `Authorization: vapid t=<jwt>, k=<public_key>` header value.
pub fn mint_vapid_authorization_header(
    config: &WebPushVapidConfig,
    endpoint: &str,
    now_secs: u64,
) -> Result<String, PushSendError> {
    let aud = origin_from_endpoint_url(endpoint)?;
    let signing_key = parse_p256_signing_key(&config.private_key)?;
    let pub_bytes = decode_base64_flexible(&config.public_key_base64url)
        .map_err(|e| PushSendError::CryptoError(format!("invalid VAPID public key: {e}")))?;
    if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
        return Err(PushSendError::CryptoError(
            "VAPID public key must be 65-byte uncompressed P-256 SEC1 point".into(),
        ));
    }
    let k_b64 = URL_SAFE_NO_PAD.encode(&pub_bytes);

    let header = serde_json::json!({
        "typ": "JWT",
        "alg": "ES256",
    });
    let claims = serde_json::json!({
        "aud": aud,
        "exp": now_secs.saturating_add(12 * 3600),
        "sub": config.subject.trim(),
    });
    let jwt = sign_es256_jwt(&header, &claims, &signing_key)?;
    Ok(format!("vapid t={jwt}, k={k_b64}"))
}

/// Encrypts a plaintext payload using RFC 8291 (`aes128gcm`) Web Push message encryption.
pub fn encrypt_web_push_aes128gcm(
    subscription: &WebPushSubscription,
    plaintext: &[u8],
) -> Result<Vec<u8>, PushSendError> {
    let mut salt = [0u8; 16];
    fill_random_bytes(&mut salt)?;
    let mut eph_scalar = [0u8; 32];
    let as_secret = loop {
        fill_random_bytes(&mut eph_scalar)?;
        if let Ok(sk) = SecretKey::from_bytes((&eph_scalar).into()) {
            break sk;
        }
    };
    encrypt_web_push_aes128gcm_with_ephemeral(subscription, plaintext, &salt, &as_secret)
}

/// Deterministic RFC 8291 (`aes128gcm`) encryption using an explicit 16-byte `salt` and ephemeral
/// P-256 `as_secret` keypair.
pub fn encrypt_web_push_aes128gcm_with_ephemeral(
    subscription: &WebPushSubscription,
    plaintext: &[u8],
    salt: &[u8; 16],
    as_secret: &SecretKey,
) -> Result<Vec<u8>, PushSendError> {
    let ua_pub_bytes = decode_base64_flexible(&subscription.keys.p256dh)
        .map_err(|e| PushSendError::InvalidToken(format!("invalid p256dh: {e}")))?;
    let ua_public = PublicKey::from_sec1_bytes(&ua_pub_bytes)
        .map_err(|e| PushSendError::InvalidToken(format!("invalid p256dh point: {e}")))?;
    let auth_secret = decode_base64_flexible(&subscription.keys.auth)
        .map_err(|e| PushSendError::InvalidToken(format!("invalid auth secret: {e}")))?;
    if auth_secret.len() != 16 {
        return Err(PushSendError::InvalidToken("Web Push auth secret must be 16 bytes".into()));
    }

    let as_public_sec1 = Sec1Point::from(as_secret.public_key());
    let as_pub_bytes = as_public_sec1.as_bytes();

    // 1. ECDH shared secret Z = ECDH(as_private, ua_public)
    let shared = diffie_hellman(as_secret.to_nonzero_scalar(), ua_public.as_affine());
    let ecdh_secret = shared.raw_secret_bytes();

    // 2. RFC 8291 §3.3: Derive 32-byte IKM from auth_secret and ecdh_secret PRK_key =
    //    HMAC-SHA-256(auth_secret, ecdh_secret) key_info = "WebPush: info\0" || ua_public (65B) ||
    //    as_public (65B) IKM = HKDF-Expand(PRK_key, key_info, 32)
    let prk_key = hkdf_extract(&auth_secret, ecdh_secret.as_slice());
    let mut key_info = Vec::with_capacity(14 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_pub_bytes);
    key_info.extend_from_slice(as_pub_bytes);
    let ikm = hkdf_expand_32(&prk_key, &key_info);

    // 3. RFC 8188 §2.2 / §2.3: Derive 16-byte CEK and 12-byte Nonce from salt and IKM PRK =
    //    HMAC-SHA-256(salt, IKM) CEK = HKDF-Expand(PRK, "Content-Encoding: aes128gcm\0", 16) NONCE
    //    = HKDF-Expand(PRK, "Content-Encoding: nonce\0", 12)
    let prk = hkdf_extract(salt, &ikm);
    let cek_block = hkdf_expand_32(&prk, b"Content-Encoding: aes128gcm\0");
    let nonce_block = hkdf_expand_32(&prk, b"Content-Encoding: nonce\0");
    let cek_bytes: [u8; 16] = cek_block[..16].try_into().unwrap();
    let nonce_bytes: [u8; 12] = nonce_block[..12].try_into().unwrap();

    // 4. Single final record: plaintext || 0x02 delimiter
    let mut record = Vec::with_capacity(plaintext.len() + 1);
    record.extend_from_slice(plaintext);
    record.push(0x02);

    let key: Key<Aes128Gcm> = cek_bytes.into();
    let nonce: Nonce<aes_gcm::aes::cipher::consts::U12> = nonce_bytes.into();
    let cipher = Aes128Gcm::new(&key);
    let ciphertext = cipher
        .encrypt(&nonce, record.as_slice())
        .map_err(|_| PushSendError::CryptoError("AES-128-GCM encryption failed".into()))?;

    // 5. RFC 8188 §2.1 binary header: salt (16B) || rs (4B BE = 4096) || idlen (1B = 65) || keyid
    //    (65B)
    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(as_pub_bytes.len() as u8);
    body.extend_from_slice(as_pub_bytes);
    body.extend_from_slice(&ciphertext);
    Ok(body)
}

/// Decrypts an RFC 8291 (`aes128gcm`) encrypted Web Push payload using the subscriber's
/// P-256 secret key and 16-byte auth secret.
pub fn decrypt_web_push_aes128gcm(
    ua_secret: &SecretKey,
    auth_secret: &[u8; 16],
    encrypted_body: &[u8],
) -> Result<Vec<u8>, PushSendError> {
    if encrypted_body.len() < 16 + 4 + 1 + 65 + 17 {
        return Err(PushSendError::InvalidMessage("aes128gcm payload too short".into()));
    }
    let salt = &encrypted_body[..16];
    let idlen = encrypted_body[20] as usize;
    let header_end = 21 + idlen;
    if idlen != 65 || encrypted_body.len() <= header_end + 16 {
        return Err(PushSendError::InvalidMessage("invalid aes128gcm keyid header".into()));
    }
    let as_pub_bytes = &encrypted_body[21..header_end];
    let ciphertext = &encrypted_body[header_end..];

    let as_public = PublicKey::from_sec1_bytes(as_pub_bytes)
        .map_err(|e| PushSendError::CryptoError(format!("invalid ephemeral public key: {e}")))?;
    let ua_public_sec1 = Sec1Point::from(ua_secret.public_key());
    let ua_pub_bytes = ua_public_sec1.as_bytes();

    let shared = diffie_hellman(ua_secret.to_nonzero_scalar(), as_public.as_affine());
    let prk_key = hkdf_extract(auth_secret, shared.raw_secret_bytes().as_slice());
    let mut key_info = Vec::with_capacity(14 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(ua_pub_bytes);
    key_info.extend_from_slice(as_pub_bytes);
    let ikm = hkdf_expand_32(&prk_key, &key_info);

    let prk = hkdf_extract(salt, &ikm);
    let cek_block = hkdf_expand_32(&prk, b"Content-Encoding: aes128gcm\0");
    let nonce_block = hkdf_expand_32(&prk, b"Content-Encoding: nonce\0");
    let cek_bytes: [u8; 16] = cek_block[..16].try_into().unwrap();
    let nonce_bytes: [u8; 12] = nonce_block[..12].try_into().unwrap();

    let key: Key<Aes128Gcm> = cek_bytes.into();
    let nonce: Nonce<aes_gcm::aes::cipher::consts::U12> = nonce_bytes.into();
    let cipher = Aes128Gcm::new(&key);
    let mut decrypted = cipher
        .decrypt(&nonce, ciphertext)
        .map_err(|_| PushSendError::CryptoError("AES-128-GCM authentication failed".into()))?;

    while decrypted.last() == Some(&0x00) {
        decrypted.pop();
    }
    if decrypted.pop() != Some(0x02) {
        return Err(PushSendError::CryptoError(
            "missing 0x02 final record delimiter in aes128gcm plaintext".into(),
        ));
    }
    Ok(decrypted)
}

/// Builds a Web Push `POST <subscription.endpoint>` request with VAPID `Authorization` and
/// RFC 8291 `aes128gcm` encrypted JSON payload (`{title, body, aether: {id, route, params,
/// channel}}`).
pub fn build_web_push_request(
    config: &WebPushVapidConfig,
    subscription_json: &str,
    message: &PushMessage,
) -> Result<PreparedPushRequest, PushSendError> {
    build_web_push_request_at(config, subscription_json, message, now_epoch_secs())
}

/// Deterministic timestamp variant of [`build_web_push_request`].
pub fn build_web_push_request_at(
    config: &WebPushVapidConfig,
    subscription_json: &str,
    message: &PushMessage,
    now_secs: u64,
) -> Result<PreparedPushRequest, PushSendError> {
    message.validate()?;
    let subscription: WebPushSubscription = serde_json::from_str(subscription_json.trim())
        .map_err(|e| {
            PushSendError::InvalidToken(format!("invalid WebPushSubscription JSON: {e}"))
        })?;
    subscription.validate().map_err(PushSendError::InvalidToken)?;

    let vapid_auth = mint_vapid_authorization_header(config, &subscription.endpoint, now_secs)?;
    let cleartext = serde_json::to_vec(&serde_json::json!({
        "title": message.title,
        "body": message.body,
        "aether": message.tap_envelope(),
    }))
    .map_err(|e| PushSendError::InvalidMessage(e.to_string()))?;

    let encrypted_body = encrypt_web_push_aes128gcm(&subscription, &cleartext)?;

    Ok(PreparedPushRequest {
        url: subscription.endpoint,
        headers: vec![
            ("authorization".to_string(), vapid_auth),
            ("content-type".to_string(), "application/octet-stream".to_string()),
            ("content-encoding".to_string(), "aes128gcm".to_string()),
            ("ttl".to_string(), config.ttl_seconds.to_string()),
        ],
        body: encrypted_body,
    })
}

// ============================================================================
// 4. Unified Multi-Transport PushDispatcher
// ============================================================================

/// Multi-transport push notification sender supporting FCM HTTP v1, APNs, and Web Push (VAPID).
#[derive(Clone)]
pub struct PushDispatcher {
    pub fcm: Option<FcmConfig>,
    pub apns: Option<ApnsConfig>,
    pub web_push: Option<WebPushVapidConfig>,
    agent: ureq::Agent,
}

impl Default for PushDispatcher {
    fn default() -> Self {
        Self {
            fcm: None,
            apns: None,
            web_push: None,
            agent: ureq::AgentBuilder::new()
                .timeout(std::time::Duration::from_secs(10))
                .redirects(0)
                .build(),
        }
    }
}

impl PushDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_fcm(mut self, fcm: FcmConfig) -> Self {
        self.fcm = Some(fcm);
        self
    }

    pub fn with_apns(mut self, apns: ApnsConfig) -> Self {
        self.apns = Some(apns);
        self
    }

    pub fn with_web_push(mut self, web_push: WebPushVapidConfig) -> Self {
        self.web_push = Some(web_push);
        self
    }

    /// Builds the provider-specific HTTP request for a stored [`PushTokenRecord`].
    pub fn build_request_for_record(
        &self,
        record: &PushTokenRecord,
        message: &PushMessage,
    ) -> Result<PreparedPushRequest, PushSendError> {
        match record.transport.as_str() {
            "fcm" => {
                let cfg = self
                    .fcm
                    .as_ref()
                    .ok_or_else(|| PushSendError::MissingTransportConfig("fcm".into()))?;
                build_fcm_v1_request(cfg, &record.token, message)
            }
            "apns" => {
                let cfg = self
                    .apns
                    .as_ref()
                    .ok_or_else(|| PushSendError::MissingTransportConfig("apns".into()))?;
                build_apns_request(cfg, &record.token, message)
            }
            "web_push" => {
                let cfg = self
                    .web_push
                    .as_ref()
                    .ok_or_else(|| PushSendError::MissingTransportConfig("web_push".into()))?;
                build_web_push_request(cfg, &record.token, message)
            }
            other => Err(PushSendError::MissingTransportConfig(other.to_string())),
        }
    }

    /// Synchronously sends a prepared push request over HTTP(S).
    pub fn execute_sync(&self, req: &PreparedPushRequest) -> Result<u16, PushSendError> {
        let mut request = self.agent.post(&req.url);
        for (k, v) in &req.headers {
            request = request.set(k.as_str(), v.as_str());
        }
        match request.send_bytes(&req.body) {
            Ok(resp) => Ok(resp.status()),
            Err(ureq::Error::Status(code, resp)) => {
                let text = resp.into_string().unwrap_or_default();
                Err(PushSendError::HttpError { status: Some(code), message: text })
            }
            Err(ureq::Error::Transport(t)) => {
                Err(PushSendError::HttpError { status: None, message: t.to_string() })
            }
        }
    }

    /// Sends a prepared push request over HTTP(S) without blocking the Tokio executor.
    pub async fn execute(&self, req: PreparedPushRequest) -> Result<u16, PushSendError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.execute_sync(&req))
            .await
            .map_err(|e| PushSendError::HttpError { status: None, message: e.to_string() })?
    }

    /// Builds and sends a push message to a single [`PushTokenRecord`].
    pub async fn send_to_record(
        &self,
        record: &PushTokenRecord,
        message: &PushMessage,
    ) -> Result<u16, PushSendError> {
        let req = self.build_request_for_record(record, message)?;
        self.execute(req).await
    }

    /// Sends `message` to all devices registered for `principal_id` in `store`.
    /// Automatically evicts tokens when the push provider responds with `404 Not Found` or `410
    /// Gone`.
    pub async fn send_to_principal(
        &self,
        store: &dyn PushTokenStore,
        principal_id: Option<&str>,
        message: &PushMessage,
    ) -> Result<usize, PushSendError> {
        message.validate()?;
        let records = store
            .list_for_principal(principal_id)
            .map_err(|e| PushSendError::InvalidMessage(e.to_string()))?;
        let mut delivered = 0usize;
        for record in &records {
            match self.send_to_record(record, message).await {
                Ok(_) => delivered += 1,
                Err(PushSendError::HttpError { status: Some(404 | 410), .. }) => {
                    let _ = store.remove(
                        record.principal_id.as_deref(),
                        &record.platform,
                        &record.token,
                        &record.transport,
                    );
                }
                Err(err) => return Err(err),
            }
        }
        Ok(delivered)
    }
}

// ============================================================================
// Internal Crypto & Encoding Helpers
// ============================================================================

pub fn now_epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Decodes base64url or standard base64 with or without `=` padding.
pub fn decode_base64_flexible(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("empty base64 string".into());
    }
    let no_pad = trimmed.trim_end_matches('=');
    let url_safe: String = no_pad
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    URL_SAFE_NO_PAD
        .decode(url_safe.as_bytes())
        .or_else(|_| STANDARD.decode(trimmed.as_bytes()))
        .map_err(|e| e.to_string())
}

fn parse_p256_signing_key(pem_or_b64: &str) -> Result<SigningKey, PushSendError> {
    let trimmed = pem_or_b64.trim();
    if trimmed.contains("-----BEGIN") {
        return SigningKey::from_pkcs8_pem(trimmed)
            .or_else(|_| SecretKey::from_sec1_pem(trimmed).map(SigningKey::from))
            .map_err(|e| {
                PushSendError::CryptoError(format!("invalid P-256 PEM private key: {e}"))
            });
    }
    let raw = decode_base64_flexible(trimmed)
        .map_err(|e| PushSendError::CryptoError(format!("invalid P-256 key base64: {e}")))?;
    if let Ok(arr) = <[u8; 32]>::try_from(raw.as_slice()) {
        return SigningKey::from_bytes((&arr).into()).map_err(|e| {
            PushSendError::CryptoError(format!("invalid 32-byte P-256 private scalar: {e}"))
        });
    }
    SigningKey::from_pkcs8_der(&raw)
        .map_err(|e| PushSendError::CryptoError(format!("invalid P-256 private key bytes: {e}")))
}

fn sign_es256_jwt(
    header: &serde_json::Value,
    claims: &serde_json::Value,
    signing_key: &SigningKey,
) -> Result<String, PushSendError> {
    let hdr_bytes =
        serde_json::to_vec(header).map_err(|e| PushSendError::CryptoError(e.to_string()))?;
    let claims_bytes =
        serde_json::to_vec(claims).map_err(|e| PushSendError::CryptoError(e.to_string()))?;
    let signing_input =
        format!("{}.{}", URL_SAFE_NO_PAD.encode(hdr_bytes), URL_SAFE_NO_PAD.encode(claims_bytes));
    let signature: Signature = signing_key.sign(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(signature.to_bytes());
    Ok(format!("{signing_input}.{sig_b64}"))
}

/// Verifies an ES256 JWT signed by `verifying_key` and returns `(header, claims)`.
pub fn verify_es256_jwt(
    jwt: &str,
    verifying_key: &VerifyingKey,
) -> Result<(serde_json::Value, serde_json::Value), PushSendError> {
    use p256::ecdsa::signature::Verifier as _;
    let parts: Vec<&str> = jwt.split('.').collect();
    if parts.len() != 3 {
        return Err(PushSendError::CryptoError("JWT must have 3 dot-separated segments".into()));
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let sig_bytes = decode_base64_flexible(parts[2])
        .map_err(|e| PushSendError::CryptoError(format!("invalid JWT signature base64: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .as_slice()
        .try_into()
        .map_err(|_| PushSendError::CryptoError("ES256 signature must be 64 bytes".into()))?;
    let sig = Signature::from_bytes((&sig_arr).into())
        .map_err(|e| PushSendError::CryptoError(format!("invalid ES256 signature: {e}")))?;
    verifying_key
        .verify(signing_input.as_bytes(), &sig)
        .map_err(|e| PushSendError::CryptoError(format!("ES256 verification failed: {e}")))?;

    let hdr_raw = decode_base64_flexible(parts[0])
        .map_err(|e| PushSendError::CryptoError(format!("invalid JWT header: {e}")))?;
    let claims_raw = decode_base64_flexible(parts[1])
        .map_err(|e| PushSendError::CryptoError(format!("invalid JWT claims: {e}")))?;
    let hdr = serde_json::from_slice(&hdr_raw)
        .map_err(|e| PushSendError::CryptoError(format!("invalid JWT header JSON: {e}")))?;
    let claims = serde_json::from_slice(&claims_raw)
        .map_err(|e| PushSendError::CryptoError(format!("invalid JWT claims JSON: {e}")))?;
    Ok((hdr, claims))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_LEN: usize = 64;
    let mut k_block = [0u8; BLOCK_LEN];
    if key.len() > BLOCK_LEN {
        let digest = Sha256::digest(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_LEN];
    let mut opad = [0x5cu8; BLOCK_LEN];
    for i in 0..BLOCK_LEN {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hkdf_extract(salt: &[u8], ikm: &[u8]) -> [u8; 32] {
    let default_salt = [0u8; 32];
    let eff_salt = if salt.is_empty() { &default_salt[..] } else { salt };
    hmac_sha256(eff_salt, ikm)
}

fn hkdf_expand_32(prk: &[u8; 32], info: &[u8]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(info.len() + 1);
    buf.extend_from_slice(info);
    buf.push(0x01);
    hmac_sha256(prk, &buf)
}

fn fill_random_bytes(dest: &mut [u8]) -> Result<(), PushSendError> {
    rand::fill(dest);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_upserts_evicts_shared_device_tokens_and_removes() {
        let store = InMemoryPushTokenStore::new();
        let payload = PushRegistrationPayload {
            app_version: "1.2.0".into(),
            locale: "en-US".into(),
            platform: "android".into(),
            token: "fcm-tok-123".into(),
            transport: "fcm".into(),
        }
        .validate()
        .unwrap();

        // Register under user-a
        store
            .upsert(PushTokenRecord::from_payload(Some("user-a".into()), payload.clone(), 100))
            .unwrap();
        assert_eq!(store.list_for_principal(Some("user-a")).unwrap().len(), 1);

        // Same physical device token re-registered under user-b evicts user-a's binding
        store
            .upsert(PushTokenRecord::from_payload(Some("user-b".into()), payload.clone(), 200))
            .unwrap();
        assert!(store.list_for_principal(Some("user-a")).unwrap().is_empty());
        let b_list = store.list_for_principal(Some("user-b")).unwrap();
        assert_eq!(b_list.len(), 1);
        assert_eq!(b_list[0].updated_at_ms, 200);

        // Unregistering with None (sign-out after token clear) removes user-b's device record
        assert!(store.remove(None, "android", "fcm-tok-123", "fcm").unwrap());
        assert!(store.list_all().unwrap().is_empty());
    }

    #[test]
    fn builds_fcm_v1_and_apns_requests_with_canonical_aether_envelope() {
        let msg = PushMessage::new("New upload", "Ada posted a video", "/watch")
            .with_id("notif-42")
            .with_param("v", "abc123")
            .with_channel("uploads");

        // 1. FCM HTTP v1
        let fcm_cfg = FcmConfig::new("demo-project", "test_oauth_access_token");
        let fcm_req = build_fcm_v1_request(&fcm_cfg, "fcm-device-token-1", &msg).unwrap();
        assert_eq!(
            fcm_req.url,
            "https://fcm.googleapis.com/v1/projects/demo-project/messages:send"
        );
        assert_eq!(fcm_req.header("authorization"), Some("Bearer test_oauth_access_token"));
        let fcm_json: serde_json::Value = serde_json::from_slice(&fcm_req.body).unwrap();
        assert_eq!(fcm_json["message"]["token"], "fcm-device-token-1");
        assert_eq!(fcm_json["message"]["notification"]["title"], "New upload");
        assert_eq!(fcm_json["message"]["android"]["notification"]["channel_id"], "uploads");
        let aether_str = fcm_json["message"]["data"]["aether"].as_str().unwrap();
        let aether_env: AetherTapEnvelope = serde_json::from_str(aether_str).unwrap();
        assert_eq!(aether_env.id.as_deref(), Some("notif-42"));
        assert_eq!(aether_env.route, "/watch");
        assert_eq!(aether_env.params.get("v").map(String::as_str), Some("abc123"));
        assert_eq!(aether_env.channel.as_deref(), Some("uploads"));

        // 2. APNs with ES256 signing key
        let scalar = [0x11u8; 32];
        let sk = SigningKey::from_bytes((&scalar).into()).unwrap();
        let vk = *sk.verifying_key();
        let sk_b64 = URL_SAFE_NO_PAD.encode(scalar);
        let apns_cfg = ApnsConfig::new(
            "com.example.stream",
            ApnsAuth::SigningKey {
                key_id: "KEY1234567".into(),
                team_id: "TEAM987654".into(),
                private_key: sk_b64,
            },
        )
        .with_sandbox(true);
        let apns_req =
            build_apns_request_at(&apns_cfg, "deadbeef0102", &msg, 1_700_000_000).unwrap();
        assert_eq!(apns_req.url, "https://api.sandbox.push.apple.com/3/device/deadbeef0102");
        assert_eq!(apns_req.header("apns-topic"), Some("com.example.stream"));
        assert_eq!(apns_req.header("apns-push-type"), Some("alert"));
        assert_eq!(apns_req.header("apns-collapse-id"), Some("notif-42"));
        let bearer_jwt = apns_req.header("authorization").unwrap().strip_prefix("bearer ").unwrap();
        let (hdr, claims) = verify_es256_jwt(bearer_jwt, &vk).unwrap();
        assert_eq!(hdr["alg"], "ES256");
        assert_eq!(hdr["kid"], "KEY1234567");
        assert_eq!(claims["iss"], "TEAM987654");
        assert_eq!(claims["iat"], 1_700_000_000);

        let apns_json: serde_json::Value = serde_json::from_slice(&apns_req.body).unwrap();
        assert_eq!(apns_json["aps"]["alert"]["title"], "New upload");
        assert_eq!(apns_json["aether"]["route"], "/watch");
        assert_eq!(apns_json["aether"]["params"]["v"], "abc123");
    }

    #[test]
    fn web_push_vapid_and_aes128gcm_round_trip() {
        // Subscriber (browser) P-256 keypair and 16-byte auth secret
        let ua_scalar = [0x22u8; 32];
        let ua_secret = SecretKey::from_bytes((&ua_scalar).into()).unwrap();
        let ua_pub_sec1 = Sec1Point::from(ua_secret.public_key());
        let auth_secret = [0x33u8; 16];

        let sub_json = serde_json::json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/sub-abc",
            "keys": {
                "p256dh": URL_SAFE_NO_PAD.encode(ua_pub_sec1.as_bytes()),
                "auth": URL_SAFE_NO_PAD.encode(auth_secret),
            }
        })
        .to_string();

        // Application server VAPID P-256 keypair
        let vapid_scalar = [0x44u8; 32];
        let vapid_secret = SecretKey::from_bytes((&vapid_scalar).into()).unwrap();
        let vapid_pub_sec1 = Sec1Point::from(vapid_secret.public_key());
        let vapid_vk = *SigningKey::from_bytes((&vapid_scalar).into()).unwrap().verifying_key();

        let vapid_cfg = WebPushVapidConfig::new(
            "mailto:ops@example.com",
            URL_SAFE_NO_PAD.encode(vapid_pub_sec1.as_bytes()),
            URL_SAFE_NO_PAD.encode(vapid_scalar),
        );

        let msg = PushMessage::new("Live now", "Stream started", "/watch")
            .with_id("web-1")
            .with_param("v", "abc123")
            .with_channel("live");

        let req = build_web_push_request_at(&vapid_cfg, &sub_json, &msg, 1_700_000_000).unwrap();
        assert_eq!(req.url, "https://fcm.googleapis.com/fcm/send/sub-abc");
        assert_eq!(req.header("content-encoding"), Some("aes128gcm"));
        assert_eq!(req.header("content-type"), Some("application/octet-stream"));
        assert_eq!(req.header("ttl"), Some("86400"));

        // Verify VAPID Authorization header JWT signature and claims
        let auth_hdr = req.header("authorization").unwrap();
        assert!(auth_hdr.starts_with("vapid t="));
        let jwt_part = auth_hdr.strip_prefix("vapid t=").unwrap().split(',').next().unwrap();
        let (_, claims) = verify_es256_jwt(jwt_part, &vapid_vk).unwrap();
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
        assert_eq!(claims["sub"], "mailto:ops@example.com");

        // Decrypt RFC 8291 aes128gcm body with subscriber private key and verify payload JSON
        let decrypted = decrypt_web_push_aes128gcm(&ua_secret, &auth_secret, &req.body).unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&decrypted).unwrap();
        assert_eq!(payload["title"], "Live now");
        assert_eq!(payload["body"], "Stream started");
        assert_eq!(payload["aether"]["id"], "web-1");
        assert_eq!(payload["aether"]["route"], "/watch");
        assert_eq!(payload["aether"]["params"]["v"], "abc123");
        assert_eq!(payload["aether"]["channel"], "live");
    }

    #[test]
    fn rejects_invalid_routes_in_push_message() {
        for bad in ["watch", "//evil.example/phish", "/watch#frag", ""] {
            let msg = PushMessage::new("t", "b", bad);
            assert!(msg.validate().is_err(), "expected {bad:?} to fail validation");
        }
    }
}
