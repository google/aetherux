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

//! Built-in `/_aether/api/v1/push/register`, `/_aether/api/v1/push/unregister`, and
//! `/_aether/sw.js` handlers.

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};

use crate::push::{now_epoch_ms, PushRegistrationPayload, PushTokenRecord};
use crate::state::ServerState;

fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (status, headers, body.to_string()).into_response()
}

/// `POST /_aether/api/v1/push/register`
///
/// Authenticates the caller via `server.auth` / `state.authenticator` when configured,
/// validates the unified `{appVersion, locale, platform, token, transport}` JSON body,
/// and upserts the registration into [`ServerState::push_token_store`].
pub async fn handle_push_register(
    headers: HeaderMap,
    State(state): State<ServerState>,
    body: Bytes,
) -> Response {
    let app_cfg = crate::config::get_cached_app_config();
    let principal_id =
        if let Some(authenticator) = crate::auth::resolve_authenticator(&state, &app_cfg) {
            match authenticator.authenticate(&headers).await {
                Ok(Some(principal)) => Some(principal.account_id),
                Ok(None) => {
                    if app_cfg.auth_policy().mode.is_enabled() {
                        return crate::auth::auth_error_response(
                            "/_aether/api/v1/push/register",
                            &crate::auth::AuthError::unauthenticated(
                                "authentication required for push registration",
                            ),
                        );
                    }
                    None
                }
                Err(err) => {
                    return crate::auth::auth_error_response("/_aether/api/v1/push/register", &err);
                }
            }
        } else if app_cfg.auth_policy().mode.is_enabled()
            && !crate::auth::config::is_dev_mode(&state.mode)
        {
            return crate::auth::auth_error_response(
                "/_aether/api/v1/push/register",
                &crate::auth::AuthError::unauthenticated(
                    "authentication required for push registration",
                ),
            );
        } else {
            None
        };

    let payload: PushRegistrationPayload = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(err) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                serde_json::json!({
                    "error": format!("invalid push registration JSON body: {err}"),
                }),
            );
        }
    };
    if let Err(err) = payload.validate() {
        return json_response(StatusCode::BAD_REQUEST, serde_json::json!({ "error": err }));
    }

    let record = PushTokenRecord::from_payload(principal_id, payload, now_epoch_ms());
    match state.push_token_store.upsert(record) {
        Ok(()) => json_response(StatusCode::OK, serde_json::json!({ "ok": true })),
        Err(err) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({ "error": err.to_string() }),
        ),
    }
}

/// `POST /_aether/api/v1/push/unregister`
///
/// Removes a push registration from [`ServerState::push_token_store`]. When the caller
/// presents valid credentials, removal is scoped to that principal; when called
/// unauthenticated during sign-out after credentials were cleared, matching tokens are
/// removed by `(platform, token, transport)`.
pub async fn handle_push_unregister(
    headers: HeaderMap,
    State(state): State<ServerState>,
    body: Bytes,
) -> Response {
    let app_cfg = crate::config::get_cached_app_config();
    let principal_id = if let Some(authenticator) =
        crate::auth::resolve_authenticator(&state, &app_cfg)
    {
        match authenticator.authenticate(&headers).await {
            Ok(Some(principal)) => Some(principal.account_id),
            Ok(None) | Err(crate::auth::AuthError::Unauthenticated(_)) => None,
            Err(err) => {
                return crate::auth::auth_error_response("/_aether/api/v1/push/unregister", &err);
            }
        }
    } else {
        None
    };

    let payload: PushRegistrationPayload = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(err) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                serde_json::json!({
                    "error": format!("invalid push unregistration JSON body: {err}"),
                }),
            );
        }
    };
    if let Err(err) = payload.validate() {
        return json_response(StatusCode::BAD_REQUEST, serde_json::json!({ "error": err }));
    }

    match state.push_token_store.remove(
        principal_id.as_deref(),
        &payload.platform,
        &payload.token,
        &payload.transport,
    ) {
        Ok(removed) => json_response(
            StatusCode::OK,
            serde_json::json!({
                "ok": true,
                "removed": removed,
            }),
        ),
        Err(err) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({ "error": err.to_string() }),
        ),
    }
}

/// `GET /_aether/sw.js`
///
/// Serves the Aether Web Push & Notification click routing Service Worker with
/// `Service-Worker-Allowed: /` so a script mounted at `/_aether/sw.js` can control root
/// scope `/`.
pub async fn handle_service_worker(State(state): State<ServerState>) -> Response {
    let dist_dir = super::get_dist_dir(&state);
    let sw_candidates = [dist_dir.join("_aether/sw.js"), dist_dir.join("sw.js")];
    let content = sw_candidates
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| aether_web_assets::EMBEDDED_SW_JS.to_string());

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    headers.insert(
        header::HeaderName::from_static("service-worker-allowed"),
        HeaderValue::from_static("/"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    (StatusCode::OK, headers, content).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{Principal, StaticCredentialsAuthenticator};
    use axum::http::Request;
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tower::ServiceExt;

    fn make_state(authenticator: Option<Arc<dyn crate::auth::Authenticator>>) -> ServerState {
        let project_root = std::env::temp_dir();
        ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: crate::config::ServerConfig::default(),
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Development,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "production".to_string(),
            project_root: project_root.clone(),
            aether_root: project_root,
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        }
    }

    #[tokio::test]
    async fn register_and_unregister_with_bearer_auth_and_account_switch() {
        let mut cfg = (*crate::config::get_cached_app_config()).clone();
        cfg.auth = Some(serde_json::json!({ "mode": "bearer" }));
        cfg.notifications = Some(serde_json::json!(true));
        let _cfg = crate::config::override_app_config_for_test(cfg);

        let auth = StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok_alice", Principal::new("acct_alice", "Alice"))
            .with_bearer_token("tok_bob", Principal::new("acct_bob", "Bob"));
        let state = make_state(Some(Arc::new(auth)));
        let app = crate::handlers::build_router(state.clone());

        // 1. Unauthenticated register when auth.mode is bearer -> 401
        let unauth_req = Request::builder()
            .method("POST")
            .uri("/_aether/api/v1/push/register")
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                r#"{"appVersion":"1.2.0","locale":"en-US","platform":"android","token":"fcm_dev_1","transport":"fcm"}"#,
            ))
            .unwrap();
        let unauth_resp = app.clone().oneshot(unauth_req).await.unwrap();
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Authenticated register as Alice -> 200 OK
        let alice_req = Request::builder()
            .method("POST")
            .uri("/_aether/api/v1/push/register")
            .header("content-type", "application/json")
            .header("authorization", "Bearer tok_alice")
            .body(axum::body::Body::from(
                r#"{"appVersion":"1.2.0","locale":"en-US","platform":"android","token":"fcm_dev_1","transport":"fcm"}"#,
            ))
            .unwrap();
        let alice_resp = app.clone().oneshot(alice_req).await.unwrap();
        assert_eq!(alice_resp.status(), StatusCode::OK);
        let alice_tokens = state.push_token_store.list_for_principal(Some("acct_alice")).unwrap();
        assert_eq!(alice_tokens.len(), 1);
        assert_eq!(alice_tokens[0].token, "fcm_dev_1");

        // 3. Account switch on same device: Bob registers same token -> evicted from Alice, bound
        //    to Bob
        let bob_req = Request::builder()
            .method("POST")
            .uri("/_aether/api/v1/push/register")
            .header("content-type", "application/json")
            .header("authorization", "Bearer tok_bob")
            .body(axum::body::Body::from(
                r#"{"appVersion":"1.2.0","locale":"en-US","platform":"android","token":"fcm_dev_1","transport":"fcm"}"#,
            ))
            .unwrap();
        let bob_resp = app.clone().oneshot(bob_req).await.unwrap();
        assert_eq!(bob_resp.status(), StatusCode::OK);
        assert!(state.push_token_store.list_for_principal(Some("acct_alice")).unwrap().is_empty());
        assert_eq!(state.push_token_store.list_for_principal(Some("acct_bob")).unwrap().len(), 1);

        // 4. Sign-out unregister (even without Authorization header after local credentials clear)
        //    -> removes token
        let unreg_req = Request::builder()
            .method("POST")
            .uri("/_aether/api/v1/push/unregister")
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                r#"{"appVersion":"1.2.0","locale":"en-US","platform":"android","token":"fcm_dev_1","transport":"fcm"}"#,
            ))
            .unwrap();
        let unreg_resp = app.clone().oneshot(unreg_req).await.unwrap();
        assert_eq!(unreg_resp.status(), StatusCode::OK);
        assert!(state.push_token_store.list_for_principal(Some("acct_bob")).unwrap().is_empty());
    }

    #[tokio::test]
    async fn service_worker_endpoint_sets_service_worker_allowed_header() {
        let state = make_state(None);
        let app = crate::handlers::build_router(state);
        let req = Request::builder()
            .method("GET")
            .uri("/_aether/sw.js")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get("service-worker-allowed").and_then(|v| v.to_str().ok()),
            Some("/")
        );
        assert_eq!(
            resp.headers().get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/javascript; charset=utf-8")
        );
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("notificationclick"), "expected embedded sw.js content");
    }

    #[tokio::test]
    async fn rejects_unversioned_aether_push_endpoints() {
        let state = make_state(None);
        let app = crate::handlers::build_router(state);
        for uri in ["/_aether/push/register", "/_aether/api/push/register"] {
            let req = Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    r#"{"appVersion":"1.0.0","locale":"en","platform":"android","token":"tok","transport":"fcm"}"#,
                ))
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "expected 404 for {uri}");
        }
    }

    #[tokio::test]
    async fn end_to_end_three_platform_registration_rotation_account_switch_and_tap_to_signed_in_route(
    ) {
        use crate::push::{
            decrypt_web_push_aes128gcm, ApnsAuth, ApnsConfig, Base64Engine as _, FcmConfig,
            PushDispatcher, PushMessage, Sec1Point, SecretKey, SigningKey, WebPushVapidConfig,
            URL_SAFE_NO_PAD,
        };
        use aether_common::notifications::{
            NotificationPayload, NotificationTapDecision, NotificationTapDeduper,
        };
        use axum::http::header::AUTHORIZATION;
        use axum::http::{HeaderMap, HeaderValue};

        let mut cfg = (*crate::config::get_cached_app_config()).clone();
        cfg.auth = Some(serde_json::json!({
            "mode": "bearer",
            "protected_routes": ["/watch"]
        }));
        cfg.notifications = Some(serde_json::json!(true));
        let _cfg = crate::config::override_app_config_for_test(cfg);

        let auth = StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok_alice", Principal::new("acct_alice", "Alice"))
            .with_bearer_token("tok_bob", Principal::new("acct_bob", "Bob"));
        let state = make_state(Some(Arc::new(auth)));
        let app = crate::handlers::build_router(state.clone());

        // Prepare Web Push subscriber P-256 keys
        let ua_scalar = [0x22u8; 32];
        let ua_secret = SecretKey::from_bytes((&ua_scalar).into()).unwrap();
        let ua_pub_sec1 = Sec1Point::from(ua_secret.public_key());
        let auth_secret = [0x33u8; 16];
        let web_sub_json = serde_json::json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/sub-e2e-1",
            "keys": {
                "p256dh": URL_SAFE_NO_PAD.encode(ua_pub_sec1.as_bytes()),
                "auth": URL_SAFE_NO_PAD.encode(auth_secret),
            }
        })
        .to_string();

        // 1. Register Android (FCM), iOS (APNs), and Web (Web Push) under Alice, then rotate
        //    Android token
        for body_json in [
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "android",
                "token": "fcm_tok_v1",
                "transport": "fcm",
            }),
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "android",
                "token": "fcm_tok_v2",
                "transport": "fcm",
            }),
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "ios",
                "token": "deadbeefcafe0123",
                "transport": "apns",
            }),
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "web",
                "token": web_sub_json,
                "transport": "web_push",
            }),
        ] {
            let req = Request::builder()
                .method("POST")
                .uri("/_aether/api/v1/push/register")
                .header("content-type", "application/json")
                .header("authorization", "Bearer tok_alice")
                .body(axum::body::Body::from(body_json.to_string()))
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }

        // Unregister rotated-out fcm_tok_v1
        let unreg_old = Request::builder()
            .method("POST")
            .uri("/_aether/api/v1/push/unregister")
            .header("content-type", "application/json")
            .header("authorization", "Bearer tok_alice")
            .body(axum::body::Body::from(
                r#"{"appVersion":"1.2.0","locale":"en-US","platform":"android","token":"fcm_tok_v1","transport":"fcm"}"#,
            ))
            .unwrap();
        assert_eq!(app.clone().oneshot(unreg_old).await.unwrap().status(), StatusCode::OK);

        // 2. Account switch from Alice -> Bob across all 3 platforms
        for body_json in [
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "android",
                "token": "fcm_tok_v2",
                "transport": "fcm",
            }),
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "ios",
                "token": "deadbeefcafe0123",
                "transport": "apns",
            }),
            serde_json::json!({
                "appVersion": "1.2.0",
                "locale": "en-US",
                "platform": "web",
                "token": web_sub_json,
                "transport": "web_push",
            }),
        ] {
            let req = Request::builder()
                .method("POST")
                .uri("/_aether/api/v1/push/register")
                .header("content-type", "application/json")
                .header("authorization", "Bearer tok_bob")
                .body(axum::body::Body::from(body_json.to_string()))
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }
        assert!(state.push_token_store.list_for_principal(Some("acct_alice")).unwrap().is_empty());
        let bob_records = state.push_token_store.list_for_principal(Some("acct_bob")).unwrap();
        assert_eq!(bob_records.len(), 3);

        // 3. Reference server PushDispatcher builds payloads for all 3 platforms for
        //    `/watch?v=abc123`
        let apns_scalar = [0x11u8; 32];
        let vapid_scalar = [0x44u8; 32];
        let vapid_secret = SecretKey::from_bytes((&vapid_scalar).into()).unwrap();
        let vapid_pub_sec1 = Sec1Point::from(vapid_secret.public_key());
        let _ = SigningKey::from_bytes((&apns_scalar).into()).unwrap();

        let dispatcher = PushDispatcher::new()
            .with_fcm(FcmConfig::new("demo-project", "test_oauth_token"))
            .with_apns(ApnsConfig::new(
                "com.example.app",
                ApnsAuth::SigningKey {
                    key_id: "KEY1234567".into(),
                    team_id: "TEAM987654".into(),
                    private_key: URL_SAFE_NO_PAD.encode(apns_scalar),
                },
            ))
            .with_web_push(WebPushVapidConfig::new(
                "mailto:ops@example.com",
                URL_SAFE_NO_PAD.encode(vapid_pub_sec1.as_bytes()),
                URL_SAFE_NO_PAD.encode(vapid_scalar),
            ));

        let allowed_routes = vec!["/".to_string(), "/watch".to_string()];

        for (idx, record) in bob_records.iter().enumerate() {
            let cold_msg = PushMessage::new("New upload", "Ada posted a video", "/watch")
                .with_id(format!("cold_{idx}"))
                .with_param("v", "abc123")
                .with_channel("uploads");
            let warm_msg = PushMessage::new("New upload", "Ada posted a video", "/watch")
                .with_id(format!("warm_{idx}"))
                .with_param("v", "abc123")
                .with_channel("uploads");

            for (is_cold, msg) in [(true, &cold_msg), (false, &warm_msg)] {
                let prepared = dispatcher.build_request_for_record(record, msg).unwrap();
                let delivered_json: serde_json::Value = match record.transport.as_str() {
                    "fcm" => {
                        let fcm_body: serde_json::Value =
                            serde_json::from_slice(&prepared.body).unwrap();
                        fcm_body["message"]["data"].clone()
                    }
                    "apns" => serde_json::from_slice(&prepared.body).unwrap(),
                    "web_push" => {
                        let cleartext =
                            decrypt_web_push_aes128gcm(&ua_secret, &auth_secret, &prepared.body)
                                .unwrap();
                        serde_json::from_slice(&cleartext).unwrap()
                    }
                    other => panic!("unexpected transport {other}"),
                };

                let parsed_payload = NotificationPayload::from_json_value(&delivered_json).unwrap();
                let mut deduper = NotificationTapDeduper::new();
                let decision = deduper.evaluate_tap(&parsed_payload, &allowed_routes, is_cold);
                let target = match (is_cold, decision) {
                    (true, NotificationTapDecision::ColdStartInitialRoute(t)) => t,
                    (false, NotificationTapDecision::WarmNavigate(t)) => t,
                    other => panic!("unexpected tap decision for {}: {other:?}", record.platform),
                };
                assert_eq!(target.full_route, "/watch?v=abc123");

                // 4. Navigating to the resolved `/watch` route authenticates Bob's signed-in
                //    principal
                let mut route_headers = HeaderMap::new();
                route_headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer tok_bob"));
                let app_cfg = crate::config::get_cached_app_config();
                let seed = crate::auth::authenticate_for_route(
                    state.authenticator.as_deref().unwrap(),
                    &route_headers,
                    &app_cfg,
                    &target.route,
                )
                .await
                .unwrap();
                assert_eq!(seed.status(), "signed_in");
                assert_eq!(seed.principal.as_ref().unwrap().account_id, "acct_bob");
            }
        }
    }
}
