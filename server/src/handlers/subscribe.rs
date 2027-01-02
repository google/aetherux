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

// SSE Subscription Handler for Mobile and Web Hot-Reloading & State Streams.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use serde::Deserialize;
use std::convert::Infallible;
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

use crate::handlers::Query;
use crate::state::ServerState;

#[derive(Debug, Default, Deserialize)]
pub struct SubscribeQuery {
    pub route: Option<String>,
    pub path: Option<String>,
    pub platform: Option<String>,
    pub client_version: Option<String>,
    /// Legacy single channel name.
    pub channel: Option<String>,
    /// Comma-separated channel list; what the web and Android clients send.
    pub channels: Option<String>,
    pub client_id: Option<String>,
    pub device: Option<String>,
    pub token: Option<String>,
}

impl SubscribeQuery {
    /// Every channel requested via `channels=` and the legacy `channel=`,
    /// trimmed, deduplicated, in request order.
    pub fn requested_channels(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let listed = self.channels.as_deref().unwrap_or_default().split(',');
        for name in listed.chain(self.channel.as_deref()) {
            let name = name.trim();
            if !name.is_empty() && !out.iter().any(|c| c == name) {
                out.push(name.to_string());
            }
        }
        out
    }
}

use std::sync::atomic::Ordering;
use std::sync::Arc;

pub fn resolve_device_name(
    query_device: Option<&str>,
    user_agent: Option<&str>,
    platform: &str,
) -> String {
    if let Some(dev) = query_device {
        let trimmed = dev.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Some(ua) = user_agent {
        if ua.contains("Pixel") {
            if let Some(pos) = ua.find("Pixel") {
                let slice = &ua[pos..];
                let end = slice.find(';').or_else(|| slice.find(')')).unwrap_or(slice.len());
                return slice[..end].trim().to_string();
            }
        }
        if ua.contains("iPhone") {
            return "iPhone".to_string();
        }
        if ua.contains("iPad") {
            return "iPad".to_string();
        }
        if ua.contains("Chrome/") && !ua.contains("Edg/") {
            let os = if ua.contains("Macintosh") {
                "macOS"
            } else if ua.contains("Windows") {
                "Windows"
            } else if ua.contains("Linux") {
                "Linux"
            } else {
                ""
            };
            return if os.is_empty() { "Chrome".to_string() } else { format!("Chrome ({})", os) };
        }
        if ua.contains("Safari/") && !ua.contains("Chrome/") {
            return "Safari".to_string();
        }
        if ua.contains("Firefox/") {
            return "Firefox".to_string();
        }
    }

    match platform {
        "android" => "Android Device".to_string(),
        "ios" => "iOS Device".to_string(),
        "macos" => "macOS Desktop".to_string(),
        "web" => "Web Browser".to_string(),
        "studio" => "Aether Studio".to_string(),
        other => other.to_string(),
    }
}

struct SseClientGuard {
    client_id: String,
    clients: Arc<
        std::sync::RwLock<std::collections::HashMap<String, crate::state::ConnectedClientInfo>>,
    >,
    active_count: Arc<std::sync::atomic::AtomicUsize>,
    device_name: String,
    platform: String,
}

impl Drop for SseClientGuard {
    fn drop(&mut self) {
        self.active_count.fetch_sub(1, Ordering::SeqCst);
        if let Ok(mut map) = self.clients.write() {
            if let Some(c) = map.get(&self.client_id) {
                if c.transport == crate::state::TransportMode::Sse {
                    map.remove(&self.client_id);
                    println!(
                        "📡 [SSE Subscribe Disconnect] Client #{} disconnected: {} ({})",
                        self.client_id, self.device_name, self.platform
                    );
                }
            }
        }
    }
}

/// Server-sent change stream (GET /_aether/api/v1/subscribe).
///
/// Every client, web and native, receives the same JSON signals; the stream is
/// deliberately not content-negotiated (browsers' `EventSource` cannot set
/// `Accept`, and the payloads are tiny). No event carries layout bytes: a
/// client that learns its view is stale refetches it through the normal layout
/// request, which is negotiated (protobuf for native, HTML/JSON for web).
///
/// | Event             | Data (JSON)                                      | Client action          |
/// |-------------------|--------------------------------------------------|------------------------|
/// | `connected`       | `{channel, route, platform, client_version}`     | Mark stream live       |
/// | `layout_update`   | `{reload: true, path?, reason, timestamp}`       | Refetch current layout |
/// | `resync_required` | `{missed}` (this subscriber lagged)              | Refetch current layout |
/// | `file_changed`    | `{path, ...}` (filtered to the subscribed route) | Informational          |
/// | `reconnect`       | `{retry_after_ms}` (graceful server shutdown)    | Stream reconnects      |
pub async fn handle_subscribe(
    Query(query): Query<SubscribeQuery>,
    headers: HeaderMap,
    State(state): State<ServerState>,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    let cur_clients = state.active_sse_clients.load(Ordering::SeqCst);
    if cur_clients >= state.config.server.max_sse_clients {
        let prob = crate::error::ProblemDetails::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            crate::error::error_codes::ERR_SDUI_MAX_SUBSCRIBERS_EXCEEDED,
            "Max SSE Subscribers Exceeded",
            format!(
                "Server reached maximum concurrent SSE client limit of {}",
                state.config.server.max_sse_clients
            ),
        );
        return prob.into_response();
    }

    // Resolved before the fields below are moved out of `query`.
    let is_dev = state.mode == "development";
    let requested_channels = query.requested_channels();
    if !is_dev && requested_channels.iter().any(|c| c.eq_ignore_ascii_case("all")) {
        let prob = crate::error::ProblemDetails::new(
            axum::http::StatusCode::FORBIDDEN,
            "SDUI_WILDCARD_CHANNEL_FORBIDDEN",
            "Wildcard SSE Channel Disabled",
            "Subscribing to wildcard channel 'all' is disabled in production",
        );
        return prob.into_response();
    }
    let route = query
        .route
        .clone()
        .or_else(|| query.path.clone())
        .unwrap_or_else(crate::config::get_default_route);

    let app_cfg = crate::config::get_cached_app_config();
    if let Some(authenticator) = crate::auth::resolve_authenticator(&state, &app_cfg) {
        if let Some(tok) = extract_subscribe_token(&headers, &query) {
            match state.sse_subscribe_tokens.verify(tok, &requested_channels) {
                Ok(_principal_id) => {}
                Err(crate::state::SubscribeTokenError::ChannelForbidden) => {
                    return crate::auth::forbidden_response(
                        "/_aether/api/v1/subscribe",
                        "SSE subscribe token is not valid for the requested channel",
                    );
                }
                Err(crate::state::SubscribeTokenError::InvalidOrExpired) => {
                    return crate::auth::unauthenticated_response(
                        "/_aether/api/v1/subscribe",
                        "Invalid or expired SSE subscribe token",
                    );
                }
            }
        } else {
            let dev_reload_only_exempt = is_dev
                && !app_cfg.auth_policy().mode.is_enabled()
                && !authenticator.requires_auth(&route, &app_cfg)
                && requested_channels.iter().all(|c| c == "development");
            match authenticator.authenticate(&headers).await {
                Ok(Some(_principal)) => {}
                Ok(None) if dev_reload_only_exempt => {}
                Ok(None) => {
                    return crate::auth::unauthenticated_response(
                        "/_aether/api/v1/subscribe",
                        "Authentication required for SSE subscribe",
                    );
                }
                Err(err) => {
                    return crate::auth::auth_error_response("/_aether/api/v1/subscribe", &err);
                }
            }
        }
    } else if app_cfg.auth_policy().mode.is_enabled()
        && !crate::auth::config::is_dev_mode(&state.mode)
    {
        return crate::auth::unauthenticated_response(
            "/_aether/api/v1/subscribe",
            "Authentication required for SSE subscribe",
        );
    }

    // Display / bookkeeping form of the subscription.
    let channel = if requested_channels.is_empty() {
        "development".to_string()
    } else {
        requested_channels.join(",")
    };

    let platform = query
        .platform
        .or_else(|| {
            headers.get("x-aether-platform").and_then(|h| h.to_str().ok()).map(|s| s.to_string())
        })
        .unwrap_or_else(|| "web".to_string());

    let client_version = query
        .client_version
        .or_else(|| {
            headers
                .get("x-aether-client-version")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "v2".to_string());

    let client_id = query.client_id.clone().unwrap_or_else(|| {
        let num = state.next_sse_counter.fetch_add(1, Ordering::SeqCst);
        format!("sse_{}", num)
    });

    let ua_str = headers.get("user-agent").and_then(|h| h.to_str().ok());
    let device_name = resolve_device_name(query.device.as_deref(), ua_str, &platform);
    let remote_addr = crate::handlers::extract_remote_addr(&headers);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let client_info = crate::state::ConnectedClientInfo {
        id: client_id.clone(),
        transport: crate::state::TransportMode::Sse,
        platform: platform.clone(),
        client_version: client_version.clone(),
        device_name: device_name.clone(),
        remote_addr,
        route: route.clone(),
        connected_at: now,
        last_seen_at: now,
        channel: channel.clone(),
    };

    if let Ok(mut map) = state.connected_clients.write() {
        map.insert(client_id.clone(), client_info);
    }
    state.active_sse_clients.fetch_add(1, Ordering::SeqCst);

    let guard = Arc::new(SseClientGuard {
        client_id: client_id.clone(),
        clients: state.connected_clients.clone(),
        active_count: state.active_sse_clients.clone(),
        device_name: device_name.clone(),
        platform: platform.clone(),
    });

    println!(
        "📡 [SSE Subscribe Connect] Client #{} connected (active: {}/{}): channel='{}', platform='{}', device='{}', client_version='{}', route='{}'",
        client_id, cur_clients + 1, state.config.server.max_sse_clients, channel, platform, device_name, client_version, route
    );

    let initial_payload = serde_json::json!({
        "event": "connected",
        "channel": channel,
        "route": route,
        "platform": platform,
        "client_version": client_version,
        "timestamp": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    });

    let initial_event = Event::default().event("connected").data(initial_payload.to_string());

    let target_input = query
        .route
        .clone()
        .or_else(|| query.path.clone())
        .or_else(|| {
            // A named channel doubles as the route to watch when no route was
            // given; the catch-all channels do not name one.
            requested_channels
                .iter()
                .find(|c| c.as_str() != "development" && c.as_str() != "all")
                .cloned()
        })
        .map(|r| r.trim().to_string());

    let src_root = state.project_root.join(&state.config.routing.src_dir);
    let resolved_subscriber = target_input
        .as_deref()
        .and_then(|r| crate::handlers::resolve_route_to_source_file(&src_root, r));

    let subscribed_canonical_route = resolved_subscriber
        .as_ref()
        .map(|r| r.canonical_route.clone())
        .or_else(|| target_input.clone());

    let subscribed_rel_src = resolved_subscriber.as_ref().map(|r| r.rel_path.clone());

    let rx = if let Some(ref tx) = state.hot_reload_tx {
        tx.subscribe()
    } else {
        let (dummy_tx, dummy_rx) = tokio::sync::broadcast::channel(1);
        drop(dummy_tx);
        dummy_rx
    };

    let stream_guard = guard.clone();
    let subscribed_channels = requested_channels.clone();
    let allow_subscriber_wildcard = is_dev;
    let stream = BroadcastStream::new(rx).filter_map(move |result| {
        let _keep_alive = &stream_guard;
        let raw_msg = match result {
            Ok(msg) => msg,
            Err(tokio_stream::wrappers::errors::BroadcastStreamRecvError::Lagged(n)) => {
                let event =
                    Event::default().event("resync_required").data(format!("{{\"missed\":{}}}", n));
                return Some(Ok::<Event, Infallible>(event));
            }
        };

        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw_msg) {
            let target_channel = json.get("channel").and_then(|c| c.as_str());
            if !subscriber_accepts_channel_in_mode(
                &subscribed_channels,
                target_channel,
                allow_subscriber_wildcard,
            ) {
                return None;
            }

            let event_type = json.get("event").and_then(|e| e.as_str()).unwrap_or("layout_update");

            if let Some(ref sub_route) = subscribed_canonical_route {
                let sub_route_clean = sub_route.trim_start_matches('/');
                let sub_src_clean =
                    subscribed_rel_src.as_deref().unwrap_or("").trim_start_matches('/');

                let ev_route = json
                    .get("route")
                    .and_then(|r| r.as_str())
                    .unwrap_or("")
                    .trim_start_matches('/');
                let ev_rel_src = json
                    .get("rel_src_path")
                    .and_then(|r| r.as_str())
                    .unwrap_or("")
                    .trim_start_matches('/');
                let ev_path =
                    json.get("path").and_then(|r| r.as_str()).unwrap_or("").trim_start_matches('/');

                let matches_route = !ev_route.is_empty()
                    && (ev_route == sub_route_clean
                        || (!sub_src_clean.is_empty() && ev_route == sub_src_clean));
                let matches_src = !ev_rel_src.is_empty()
                    && (ev_rel_src == sub_route_clean
                        || (!sub_src_clean.is_empty() && ev_rel_src == sub_src_clean)
                        || ev_rel_src.starts_with(sub_route_clean)
                        || (!sub_src_clean.is_empty() && ev_rel_src.starts_with(sub_src_clean)));
                let matches_path = !ev_path.is_empty()
                    && (ev_path.ends_with(sub_route_clean)
                        || (!sub_src_clean.is_empty() && ev_path.ends_with(sub_src_clean)));

                if !matches_route && !matches_src && !matches_path && event_type == "file_changed" {
                    return None;
                }
            }

            let event = Event::default().event(event_type).data(raw_msg);
            Some(Ok::<Event, Infallible>(event))
        } else {
            let event = Event::default().event("layout_update").data(raw_msg);
            Some(Ok::<Event, Infallible>(event))
        }
    });

    let initial_stream = tokio_stream::iter(vec![Ok::<Event, Infallible>(initial_event)]);
    let combined_stream = initial_stream.chain(stream);

    let heartbeat_secs = state.config.server.sse_heartbeat_secs.max(1);
    let sse = Sse::new(combined_stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(heartbeat_secs)).text("ping"));

    (
        [
            (axum::http::header::CACHE_CONTROL, "no-cache, no-transform"),
            (axum::http::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        sse,
    )
        .into_response()
}

/// Whether a subscriber listening to `subscribed_channels` should receive a
/// broadcast event targeted at `target_channel`.
///
/// Events without a target channel (`None` or empty) or targeted at `"all"` are
/// delivered to all subscribers. Events targeted at `"development"` are
/// delivered to default subscribers (`subscribed_channels.is_empty()`),
/// `"development"`, and `"all"`. Events targeted at a specific named channel are
/// delivered only to subscribers that requested that channel or `"all"`.
pub fn subscriber_accepts_channel(
    subscribed_channels: &[String],
    target_channel: Option<&str>,
) -> bool {
    subscriber_accepts_channel_in_mode(subscribed_channels, target_channel, true)
}

pub fn subscriber_accepts_channel_in_mode(
    subscribed_channels: &[String],
    target_channel: Option<&str>,
    allow_subscriber_wildcard: bool,
) -> bool {
    let Some(target) = target_channel.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    if target == "all" {
        return true;
    }
    if subscribed_channels.is_empty() {
        return target == "development";
    }
    subscribed_channels
        .iter()
        .any(|c| c == target || (allow_subscriber_wildcard && c.eq_ignore_ascii_case("all")))
}

fn state_delta_to_json_array(
    delta: layout_rust_proto::StateDeltaView<'_>,
) -> Vec<serde_json::Value> {
    let mut ops = Vec::with_capacity(delta.operations().len());
    for op in delta.operations() {
        let op_name = match op.op() {
            layout_rust_proto::PatchOpType::PatchOpAdd => "add",
            layout_rust_proto::PatchOpType::PatchOpRemove => "remove",
            layout_rust_proto::PatchOpType::PatchOpMove => "move",
            _ => "replace",
        };
        let mut obj = serde_json::Map::new();
        obj.insert("op".to_string(), serde_json::Value::String(op_name.to_string()));
        let path = op.state_path().to_str().unwrap_or("");
        if !path.is_empty() {
            obj.insert("state_path".to_string(), serde_json::Value::String(path.to_string()));
        }
        if op.has_value() {
            obj.insert(
                "value".to_string(),
                aether_literal_json::literal_value_to_json(&op.value()),
            );
        }
        let entity_type = op.entity_type().to_str().unwrap_or("");
        let entity_id = op.entity_id().to_str().unwrap_or("");
        if !entity_id.is_empty() {
            let key = if entity_type.is_empty() {
                entity_id.to_string()
            } else {
                format!("{}:{}", entity_type, entity_id)
            };
            obj.insert("entity_key".to_string(), serde_json::Value::String(key));
        }
        ops.push(serde_json::Value::Object(obj));
    }
    ops
}

fn is_valid_state_patch_op(op: layout_rust_proto::StatePatchOperationView<'_>) -> bool {
    !op.state_path().is_empty()
        || !op.path().is_empty()
        || !op.entity_id().is_empty()
        || !op.set_id().is_empty()
        || !op.session_path().is_empty()
        || !op.storage_path().is_empty()
        || op.has_command_key()
}

fn is_valid_state_delta(delta: layout_rust_proto::StateDeltaView<'_>) -> bool {
    !delta.operations().is_empty() && delta.operations().iter().all(is_valid_state_patch_op)
}

fn is_valid_tree_patch(patch: layout_rust_proto::TreePatchView<'_>) -> bool {
    (patch.has_insert() && patch.insert().has_node())
        || (patch.has_update() && !patch.update().node_id().is_empty() && patch.update().has_node())
        || (patch.has_remove() && !patch.remove().node_id().is_empty())
}

fn is_valid_tree_patches(patches: layout_rust_proto::TreePatchesView<'_>) -> bool {
    !patches.patches().is_empty() && patches.patches().iter().all(is_valid_tree_patch)
}

fn is_valid_style_table(styles: layout_rust_proto::StyleTableView<'_>) -> bool {
    !styles.styles_hash().is_empty()
        || !styles.layouts().is_empty()
        || !styles.texts().is_empty()
        || !styles.paints().is_empty()
        || !styles.sets().is_empty()
}

fn insert_tree_patches_into_push_map(
    channel: &str,
    map: &mut serde_json::Map<String, serde_json::Value>,
    patches: layout_rust_proto::TreePatchesView<'_>,
    route_styles: Option<layout_rust_proto::StyleTableView<'_>>,
) {
    use aether_web_ssr::ProtoSerialize as _;
    let route = if channel.starts_with('/') { channel.to_string() } else { format!("/{channel}") };
    let app_cfg = crate::config::get_cached_app_config();
    let mut owned_patches = patches.to_owned();
    let is_trusted = app_cfg.is_route_trusted(&route)
        && !crate::script_provenance::patches_carry_executable_scripts(&owned_patches);
    if !is_trusted {
        crate::jit::web::prune_untrusted_native_view_capabilities_on_patches(
            &mut owned_patches,
            &route,
            &app_cfg,
        );
    }
    if let Ok(bytes) = owned_patches.serialize() {
        if !bytes.is_empty() {
            map.insert(
                "tree_patches_proto".to_string(),
                serde_json::Value::String(crate::compression::base64_encode(&bytes)),
            );
        }
    }
    if let Some(styles) = route_styles {
        if let Ok(bytes) = styles.to_owned().serialize() {
            if !bytes.is_empty() {
                map.insert(
                    "route_styles_proto".to_string(),
                    serde_json::Value::String(crate::compression::base64_encode(&bytes)),
                );
            }
        }
    }
    let frozen =
        aether_web_ssr::FrozenAtomicRegistry::new(aether_web_ssr::CompilationMode::Development);
    if let Ok(bundle) = aether_web_ssr::transcode_tree_patches(
        &owned_patches,
        &route,
        "{}",
        true,
        &frozen,
        is_trusted,
    ) {
        let patch_route = aether_web_ssr::tree_patch_script_route(&route);
        crate::route_scripts::register(&patch_route, &bundle.route_scripts);
        if let Ok(mut bundle_json) = serde_json::to_value(&bundle) {
            if let (serde_json::Value::Object(ref mut bmap), Some(proto_b64)) =
                (&mut bundle_json, map.get("tree_patches_proto").cloned())
            {
                bmap.insert("tree_patches_proto".to_string(), proto_b64);
            }
            map.insert("tree_patches".to_string(), bundle_json);
        }
    }
}

fn protobuf_payload_to_push_json(
    channel: &str,
    payload: &[u8],
) -> Result<serde_json::Value, String> {
    use aether_web_ssr::ProtoParse as _;

    if let Ok(ar) = layout_rust_proto::ActionResponse::parse(payload) {
        let has_delta = ar.has_state_delta() && is_valid_state_delta(ar.state_delta());
        let has_patches = ar.has_tree_patches() && is_valid_tree_patches(ar.tree_patches());
        let has_styles = ar.has_route_styles() && is_valid_style_table(ar.route_styles());
        if has_delta || has_patches || has_styles {
            let mut map = serde_json::Map::new();
            map.insert("channel".to_string(), serde_json::Value::String(channel.to_string()));
            if has_delta {
                map.insert(
                    "state_delta".to_string(),
                    serde_json::Value::Array(state_delta_to_json_array(ar.state_delta())),
                );
            }
            if has_patches {
                insert_tree_patches_into_push_map(
                    channel,
                    &mut map,
                    ar.tree_patches(),
                    ar.has_route_styles().then(|| ar.route_styles()),
                );
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("tree_patches".to_string()),
                );
            } else if has_styles {
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("layout_update".to_string()),
                );
                map.insert("reload".to_string(), serde_json::Value::Bool(true));
            } else {
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("state_delta".to_string()),
                );
            }
            return Ok(serde_json::Value::Object(map));
        }
    }

    if let Ok(lr) = layout_rust_proto::LayoutResponse::parse(payload) {
        let has_delta = lr.has_state_delta() && is_valid_state_delta(lr.state_delta());
        let has_patches = lr.has_tree_patches() && is_valid_tree_patches(lr.tree_patches());
        let has_visual_tree = !lr.visual_tree().is_empty()
            && layout_rust_proto::UIScreen::parse(lr.visual_tree()).is_ok_and(|s| s.has_root());
        let dyn_obj_opt = (!lr.dynamic_state().is_empty())
            .then(|| serde_json::from_slice::<serde_json::Value>(lr.dynamic_state()).ok())
            .flatten()
            .and_then(|v| match v {
                serde_json::Value::Object(m) => Some(m),
                _ => None,
            });
        let has_dyn_state = dyn_obj_opt.is_some();
        if has_delta || has_patches || has_visual_tree || has_dyn_state {
            let mut map = serde_json::Map::new();
            map.insert("channel".to_string(), serde_json::Value::String(channel.to_string()));
            if has_delta {
                map.insert(
                    "state_delta".to_string(),
                    serde_json::Value::Array(state_delta_to_json_array(lr.state_delta())),
                );
            }
            if let Some(dyn_obj) = dyn_obj_opt {
                map.insert("dynamic_state".to_string(), serde_json::Value::Object(dyn_obj));
            }
            if let Ok(lfh) = lr.lfh().to_str() {
                if !lfh.is_empty() {
                    map.insert("lfh".to_string(), serde_json::Value::String(lfh.to_string()));
                }
            }
            if has_patches && !has_visual_tree {
                insert_tree_patches_into_push_map(
                    channel,
                    &mut map,
                    lr.tree_patches(),
                    lr.has_route_styles().then(|| lr.route_styles()),
                );
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("tree_patches".to_string()),
                );
            } else if has_visual_tree {
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("layout_update".to_string()),
                );
                map.insert("reload".to_string(), serde_json::Value::Bool(true));
            } else {
                map.insert(
                    "event".to_string(),
                    serde_json::Value::String("state_delta".to_string()),
                );
            }
            return Ok(serde_json::Value::Object(map));
        }
    }

    if let Ok(sd) = layout_rust_proto::StateDelta::parse(payload) {
        if is_valid_state_delta(sd.as_view()) {
            let mut map = serde_json::Map::new();
            map.insert("channel".to_string(), serde_json::Value::String(channel.to_string()));
            map.insert("event".to_string(), serde_json::Value::String("state_delta".to_string()));
            map.insert(
                "state_delta".to_string(),
                serde_json::Value::Array(state_delta_to_json_array(sd.as_view())),
            );
            return Ok(serde_json::Value::Object(map));
        }
    }

    if let Ok(tp) = layout_rust_proto::TreePatches::parse(payload) {
        if is_valid_tree_patches(tp.as_view()) {
            let mut map = serde_json::Map::new();
            map.insert("channel".to_string(), serde_json::Value::String(channel.to_string()));
            insert_tree_patches_into_push_map(channel, &mut map, tp.as_view(), None);
            map.insert("event".to_string(), serde_json::Value::String("tree_patches".to_string()));
            return Ok(serde_json::Value::Object(map));
        }
    }

    Err("publish payload must be a JSON object or non-empty ActionResponse / LayoutResponse / StateDelta / TreePatches protobuf".to_string())
}

/// Normalizes a JSON or Protobuf publish payload into the JSON push envelope
/// broadcast over the SSE stream.
pub fn normalize_publish_payload(
    channel: &str,
    payload: &[u8],
) -> Result<serde_json::Value, String> {
    let channel = channel.trim();
    if channel.is_empty() {
        return Err("channel must not be empty".to_string());
    }
    if payload.is_empty() {
        return Err("publish payload must not be empty".to_string());
    }
    let trimmed = {
        let start = payload.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(payload.len());
        &payload[start..]
    };
    if trimmed.starts_with(b"{") {
        match serde_json::from_slice::<serde_json::Value>(payload) {
            Ok(serde_json::Value::Object(mut map)) => {
                map.insert("channel".to_string(), serde_json::Value::String(channel.to_string()));
                if !map.contains_key("tree_patches_proto") && !map.contains_key("treePatchesProto")
                {
                    if let Some(proto_b64) =
                        ["tree_patches", "treePatches", "web_patches", "webPatches"]
                            .iter()
                            .find_map(|k| map.get(*k).and_then(|v| v.as_object()))
                            .and_then(|obj| {
                                obj.get("tree_patches_proto")
                                    .or_else(|| obj.get("treePatchesProto"))
                                    .cloned()
                            })
                    {
                        map.insert("tree_patches_proto".to_string(), proto_b64);
                    }
                }
                let has_event =
                    map.get("event").and_then(|v| v.as_str()).is_some_and(|s| !s.trim().is_empty());
                if !has_event {
                    let default_event = if map.get("reload") == Some(&serde_json::Value::Bool(true))
                    {
                        "layout_update"
                    } else if map.contains_key("tree_patches")
                        || map.contains_key("treePatches")
                        || map.contains_key("web_patches")
                        || map.contains_key("webPatches")
                        || map.contains_key("tree_patches_proto")
                        || map.contains_key("treePatchesProto")
                    {
                        "tree_patches"
                    } else if map.contains_key("state_delta")
                        || map.contains_key("dynamic_state")
                        || map.contains_key("patch")
                        || map.contains_key("operations")
                    {
                        "state_delta"
                    } else if map.contains_key("visual_tree") || map.contains_key("lfh") {
                        "layout_response"
                    } else {
                        "message"
                    };
                    map.insert(
                        "event".to_string(),
                        serde_json::Value::String(default_event.to_string()),
                    );
                }
                return Ok(serde_json::Value::Object(map));
            }
            Ok(_) => {
                return Err("JSON publish payload must be an object".to_string());
            }
            Err(e) => {
                return Err(format!("invalid JSON publish payload: {e}"));
            }
        }
    }
    protobuf_payload_to_push_json(channel, payload)
}

/// Publishes a JSON or Protobuf update payload to all subscribers on `channel`.
/// Returns the number of matching active subscribers notified.
pub fn publish_to_channel(
    state: &ServerState,
    channel: &str,
    payload: &[u8],
) -> Result<usize, String> {
    let channel = channel.trim();
    let envelope = normalize_publish_payload(channel, payload)?;
    let msg = envelope.to_string();

    let matching_connected = state
        .connected_clients
        .read()
        .ok()
        .map(|clients| {
            if clients.is_empty() {
                None
            } else {
                Some(
                    clients
                        .values()
                        .filter(|c| {
                            let subs: Vec<String> = c
                                .channel
                                .split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect();
                            subscriber_accepts_channel_in_mode(
                                &subs,
                                Some(channel),
                                state.mode == "development",
                            )
                        })
                        .count(),
                )
            }
        })
        .flatten();

    let raw_sent =
        if let Some(ref tx) = state.hot_reload_tx { tx.send(msg).unwrap_or(0) } else { 0 };

    Ok(matching_connected.unwrap_or(raw_sent))
}

fn extract_subscribe_token<'a>(
    headers: &'a HeaderMap,
    query: &'a SubscribeQuery,
) -> Option<&'a str> {
    if let Some(val) = headers.get("x-aether-subscribe-token").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    query.token.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

#[derive(Debug, Default, Deserialize)]
pub struct SubscribeTokenRequest {
    #[serde(default)]
    pub channels: Vec<String>,
}

/// Mints a short-lived opaque SSE subscribe token (`POST /_aether/api/v1/subscribe/token`).
///
/// Browser `EventSource` cannot attach custom `Authorization` headers; authenticated
/// callers exchange their Bearer/session credential here for an opaque short-lived
/// token that can be passed via `?token=` or `X-Aether-Subscribe-Token` to
/// `GET /_aether/api/v1/subscribe`.
pub async fn handle_subscribe_token(
    headers: HeaderMap,
    Query(query): Query<SubscribeQuery>,
    State(state): State<ServerState>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::http::{header, HeaderValue, StatusCode};
    use axum::response::IntoResponse;

    let mut requested = query.requested_channels();
    if !body.is_empty() {
        let parsed: SubscribeTokenRequest = match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
                    axum::Json(serde_json::json!({
                        "status": "error",
                        "message": format!("invalid subscribe token request JSON: {err}"),
                    })),
                )
                    .into_response();
            }
        };
        for ch in parsed.channels {
            let trimmed = ch.trim();
            if !trimmed.is_empty() && !requested.iter().any(|c| c == trimmed) {
                requested.push(trimmed.to_string());
            }
        }
    }

    let is_dev = state.mode == "development";
    if !is_dev && requested.iter().any(|c| c.eq_ignore_ascii_case("all")) {
        let prob = crate::error::ProblemDetails::new(
            StatusCode::FORBIDDEN,
            "SDUI_WILDCARD_CHANNEL_FORBIDDEN",
            "Wildcard SSE Channel Disabled",
            "Subscribing to wildcard channel 'all' is disabled in production",
        );
        return prob.into_response();
    }

    let app_cfg = crate::config::get_cached_app_config();
    let principal = if let Some(authenticator) =
        crate::auth::resolve_authenticator(&state, &app_cfg)
    {
        match authenticator.authenticate(&headers).await {
            Ok(Some(p)) => Some(p),
            Ok(None) => {
                return crate::auth::unauthenticated_response(
                    "/_aether/api/v1/subscribe/token",
                    "Authentication required for SSE subscribe token",
                );
            }
            Err(err) => {
                return crate::auth::auth_error_response("/_aether/api/v1/subscribe/token", &err);
            }
        }
    } else if app_cfg.auth_policy().mode.is_enabled()
        && !crate::auth::config::is_dev_mode(&state.mode)
    {
        return crate::auth::unauthenticated_response(
            "/_aether/api/v1/subscribe/token",
            "Authentication required for SSE subscribe token",
        );
    } else {
        None
    };

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    crate::auth::insert_auth_vary_headers(&mut resp_headers);

    let Some(principal) = principal else {
        return (
            StatusCode::OK,
            resp_headers,
            serde_json::json!({
                "token": serde_json::Value::Null,
                "auth_required": false,
            })
            .to_string(),
        )
            .into_response();
    };

    let scoped =
        if requested.is_empty() { Some(vec!["development".to_string()]) } else { Some(requested) };
    let (token, expires_in_secs) = state.sse_subscribe_tokens.issue(&principal.account_id, scoped);
    (
        StatusCode::OK,
        resp_headers,
        serde_json::json!({
            "token": token,
            "expires_in_secs": expires_in_secs,
            "auth_required": true,
        })
        .to_string(),
    )
        .into_response()
}

fn extract_publish_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    if let Some(val) = headers.get("x-aether-publish-token").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    let auth = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok())?;
    let (scheme, token) = auth.trim().split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    None
}

/// HTTP publish endpoint (`POST /_aether/api/v1/publish?channel={name}`).
pub async fn handle_publish(
    headers: axum::http::HeaderMap,
    Query(query): Query<SubscribeQuery>,
    State(state): State<ServerState>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    if state.mode != "development" {
        let app_cfg = crate::config::get_cached_app_config();
        let expected_token = state
            .config
            .server
            .publish_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                app_cfg.server.publish_token.as_deref().map(str::trim).filter(|s| !s.is_empty())
            });
        let Some(expected) = expected_token else {
            return (
                axum::http::StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({
                    "status": "error",
                    "message": "HTTP publish endpoint is disabled in production",
                })),
            )
                .into_response();
        };
        let Some(presented) = extract_publish_token(&headers) else {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({
                    "status": "error",
                    "message": "Missing publish authorization token",
                })),
            )
                .into_response();
        };
        if !crate::auth::constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
            return (
                axum::http::StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({
                    "status": "error",
                    "message": "Invalid publish authorization token",
                })),
            )
                .into_response();
        }
    }

    let channels = query.requested_channels();
    if channels.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({
                "status": "error",
                "message": "Missing required query parameter 'channel' or 'channels'",
            })),
        )
            .into_response();
    }

    let mut total_subscribers = 0usize;
    for ch in &channels {
        match publish_to_channel(&state, ch, &body) {
            Ok(n) => total_subscribers = total_subscribers.saturating_add(n),
            Err(err) => {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    axum::Json(serde_json::json!({
                        "status": "error",
                        "message": err,
                    })),
                )
                    .into_response();
            }
        }
    }

    (
        axum::http::StatusCode::OK,
        axum::Json(serde_json::json!({
            "status": "ok",
            "channels": channels,
            "subscribers": total_subscribers,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requested_channels_merges_list_and_legacy_param() {
        let query = SubscribeQuery {
            channels: Some("alpha, beta,,alpha".to_string()),
            channel: Some("gamma".to_string()),
            ..Default::default()
        };
        assert_eq!(query.requested_channels(), vec!["alpha", "beta", "gamma"]);
    }

    #[test]
    fn requested_channels_is_empty_without_params() {
        assert!(SubscribeQuery::default().requested_channels().is_empty());
        let legacy = SubscribeQuery { channel: Some("dev".to_string()), ..Default::default() };
        assert_eq!(legacy.requested_channels(), vec!["dev"]);
    }

    #[test]
    fn subscriber_accepts_channel_filters_named_channels() {
        let alpha_beta = vec!["alpha".to_string(), "beta".to_string()];
        assert!(subscriber_accepts_channel(&alpha_beta, None));
        assert!(subscriber_accepts_channel(&alpha_beta, Some("")));
        assert!(subscriber_accepts_channel(&alpha_beta, Some("all")));
        assert!(subscriber_accepts_channel(&alpha_beta, Some("alpha")));
        assert!(subscriber_accepts_channel(&alpha_beta, Some("beta")));
        assert!(!subscriber_accepts_channel(&alpha_beta, Some("gamma")));
        assert!(!subscriber_accepts_channel(&alpha_beta, Some("development")));

        let default_sub: Vec<String> = Vec::new();
        assert!(subscriber_accepts_channel(&default_sub, None));
        assert!(subscriber_accepts_channel(&default_sub, Some("development")));
        assert!(!subscriber_accepts_channel(&default_sub, Some("alpha")));

        let catch_all = vec!["all".to_string()];
        assert!(subscriber_accepts_channel(&catch_all, Some("alpha")));
        assert!(subscriber_accepts_channel(&catch_all, Some("development")));
    }

    #[test]
    fn normalize_publish_payload_accepts_json_and_protobuf() {
        use aether_web_ssr::ProtoSerialize as _;

        let json_env = normalize_publish_payload(
            "matches/101",
            br#"{"dynamic_state":{"scoreHome":2,"scoreAway":1}}"#,
        )
        .expect("json publish payload");
        assert_eq!(json_env["channel"], "matches/101");
        assert_eq!(json_env["event"], "state_delta");
        assert_eq!(json_env["dynamic_state"]["scoreHome"], 2);

        let mut delta = layout_rust_proto::StateDelta::new();
        delta
            .operations_mut()
            .push(aether_literal_json::replace_op("scoreHome", &serde_json::json!(3)));
        let mut ar = layout_rust_proto::ActionResponse::new();
        ar.set_state_delta(delta);
        let bytes = ar.serialize().expect("serialize ActionResponse");

        let pb_env =
            normalize_publish_payload("matches/101", &bytes).expect("protobuf publish payload");
        assert_eq!(pb_env["channel"], "matches/101");
        assert_eq!(pb_env["event"], "state_delta");
        assert_eq!(pb_env["state_delta"][0]["op"], "replace");
        assert_eq!(pb_env["state_delta"][0]["state_path"], "scoreHome");
        assert_eq!(pb_env["state_delta"][0]["value"], 3);

        // Bare StateDelta must disambiguate from LayoutResponse.dynamic_state (field 3).
        let mut bare_delta = layout_rust_proto::StateDelta::new();
        bare_delta
            .operations_mut()
            .push(aether_literal_json::replace_op("scoreAway", &serde_json::json!(4)));
        let bare_sd_env = normalize_publish_payload(
            "matches/101",
            &bare_delta.serialize().expect("serialize StateDelta"),
        )
        .expect("bare StateDelta publish payload");
        assert_eq!(bare_sd_env["event"], "state_delta");
        assert_eq!(bare_sd_env["state_delta"][0]["state_path"], "scoreAway");
        assert_eq!(bare_sd_env["state_delta"][0]["value"], 4);

        // ActionResponse with tree_patches emits event=tree_patches, tree_patches_proto, and
        // tree_patches (without reload=true).
        let mut node = layout_rust_proto::UINode::new();
        node.set_id("live-banner");
        node.set_type(layout_rust_proto::NodeType::Text);
        node.set_text_value("Goal!");
        let mut patch = layout_rust_proto::TreePatch::new();
        patch.insert_mut().set_parent_id("root");
        patch.insert_mut().set_index(0);
        patch.insert_mut().set_node(node);
        let mut tp = layout_rust_proto::TreePatches::new();
        tp.patches_mut().push(patch);

        let mut ar_tp = layout_rust_proto::ActionResponse::new();
        ar_tp.set_tree_patches(tp.clone());
        let ar_tp_env = normalize_publish_payload(
            "matches/101",
            &ar_tp.serialize().expect("serialize ActionResponse with tree_patches"),
        )
        .expect("ActionResponse tree_patches publish payload");
        assert_eq!(ar_tp_env["event"], "tree_patches");
        assert!(ar_tp_env.get("reload").is_none(), "tree_patches must not force reload=true");
        assert!(ar_tp_env["tree_patches_proto"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(ar_tp_env["tree_patches"]["patches"][0]["op"], "insert");

        // Bare TreePatches also emits event=tree_patches, tree_patches_proto, and tree_patches.
        let bare_tp_env = normalize_publish_payload(
            "matches/101",
            &tp.serialize().expect("serialize bare TreePatches"),
        )
        .expect("bare TreePatches publish payload");
        assert_eq!(bare_tp_env["event"], "tree_patches");
        assert!(bare_tp_env.get("reload").is_none());
        assert!(bare_tp_env["tree_patches_proto"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(bare_tp_env["tree_patches"]["patches"][0]["target_id"], "root");
    }

    #[tokio::test]
    async fn production_gates_http_publish_and_wildcard_subscribe() {
        use axum::{
            body::Body,
            http::{header, Request, StatusCode},
        };
        use std::collections::HashMap;
        use std::sync::{Arc, RwLock};
        use tower::ServiceExt;

        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let (tx, _rx) = tokio::sync::broadcast::channel::<String>(16);
        let base_state = || crate::state::ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: Some(tx.clone()),
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: crate::config::ServerConfig::default(),
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Production,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "production".to_string(),
            project_root: std::path::PathBuf::from("."),
            aether_root: std::path::PathBuf::from("."),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };

        // 1. Default production: HTTP publish and wildcard `?channel=all` subscribe are rejected.
        let prod_app = crate::handlers::build_router(base_state());
        let pub_res = prod_app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/publish?channel=news")
                    .body(Body::from(r#"{"title":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pub_res.status(), StatusCode::FORBIDDEN);

        for uri in
            ["/_aether/api/v1/subscribe?channel=all", "/_aether/api/v1/subscribe?channels=news,ALL"]
        {
            let sub_res = prod_app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(sub_res.status(), StatusCode::FORBIDDEN, "expected 403 for {uri}");
        }

        // Named channel subscribe remains allowed in production.
        let named_sub = prod_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/v1/subscribe?channel=news")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(named_sub.status(), StatusCode::OK);

        // In-process publish still works in production without HTTP token.
        let mut rx_probe = tx.subscribe();
        let delivered =
            publish_to_channel(&base_state(), "news", br#"{"title":"in-process"}"#).unwrap();
        assert!(delivered >= 1);
        assert!(rx_probe.try_recv().unwrap().contains("in-process"));

        // 2. Production with publish_token enforces token checks.
        let mut tokenized = base_state();
        tokenized.config.server.publish_token = Some("top-secret-publish-token".to_string());
        let token_app = crate::handlers::build_router(tokenized);

        let missing = token_app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/publish?channel=news")
                    .body(Body::from(r#"{"title":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);

        let wrong = token_app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/publish?channel=news")
                    .header(header::AUTHORIZATION, "Bearer wrong")
                    .body(Body::from(r#"{"title":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

        let bearer_ok = token_app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/publish?channel=news")
                    .header(header::AUTHORIZATION, "Bearer top-secret-publish-token")
                    .body(Body::from(r#"{"title":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bearer_ok.status(), StatusCode::OK);

        let header_ok = token_app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/publish?channel=news")
                    .header("x-aether-publish-token", "top-secret-publish-token")
                    .body(Body::from(r#"{"title":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(header_ok.status(), StatusCode::OK);

        // 3. Development mode retains wildcard `all` and open publish.
        let mut dev_state = base_state();
        dev_state.mode = "development".to_string();
        let dev_app = crate::handlers::build_router(dev_state);
        assert_eq!(
            dev_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/_aether/api/v1/subscribe?channel=all")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            dev_app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/_aether/api/v1/publish?channel=news")
                        .body(Body::from(r#"{"title":"dev"}"#))
                        .unwrap(),
                )
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );

        assert!(!subscriber_accepts_channel_in_mode(&["all".to_string()], Some("secret"), false));
    }

    #[tokio::test]
    async fn authenticated_subscribe_and_short_lived_subscribe_token_enforced() {
        use axum::{
            body::Body,
            http::{header, Request, StatusCode},
        };
        use std::collections::HashMap;
        use std::sync::{Arc, RwLock};
        use tower::ServiceExt;

        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let auth = crate::auth::StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok_ada", crate::auth::Principal::new("u_ada", "Ada"))
            .with_cookie("ae_sid", "sid_grace", crate::auth::Principal::new("u_grace", "Grace"));
        let (tx, _rx) = tokio::sync::broadcast::channel::<String>(16);
        let state = crate::state::ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: Some(tx),
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: crate::config::ServerConfig::default(),
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Production,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "production".to_string(),
            project_root: std::path::PathBuf::from("."),
            aether_root: std::path::PathBuf::from("."),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: Some(Arc::new(auth)),
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };
        let app = crate::handlers::build_router(state.clone());

        // 1. Unauthenticated subscribe and token requests are rejected (401).
        for (method, uri) in [
            ("GET", "/_aether/api/v1/subscribe?channel=news"),
            ("POST", "/_aether/api/v1/subscribe/token"),
        ] {
            let res = app
                .clone()
                .oneshot(Request::builder().method(method).uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{method} {uri}");
        }

        // 2. Mint a channel-scoped subscribe token using Bearer auth.
        let mint_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/subscribe/token")
                    .header(header::AUTHORIZATION, "Bearer tok_ada")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"channels":["news"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mint_res.status(), StatusCode::OK);
        assert_eq!(mint_res.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let mint_bytes = axum::body::to_bytes(mint_res.into_body(), 4096).await.unwrap();
        let mint_json: serde_json::Value = serde_json::from_slice(&mint_bytes).unwrap();
        let token = mint_json["token"].as_str().expect("opaque subscribe token");
        assert!(!token.is_empty());
        assert_eq!(mint_json["expires_in_secs"], 60);

        // 3. Token works via ?token= (EventSource) and X-Aether-Subscribe-Token (native).
        let q_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/_aether/api/v1/subscribe?channels=news&token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(q_res.status(), StatusCode::OK);

        let hdr_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/v1/subscribe?channels=news")
                    .header("x-aether-subscribe-token", token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hdr_res.status(), StatusCode::OK);

        // 4. Channel escalation with a scoped token is forbidden (403).
        let esc_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/_aether/api/v1/subscribe?channels=secret&token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(esc_res.status(), StatusCode::FORBIDDEN);

        // 5. Bogus or expired token is rejected (401).
        let bad_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/v1/subscribe?channels=news&token=bogus-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_res.status(), StatusCode::UNAUTHORIZED);

        let (expired_tok, _) = state.sse_subscribe_tokens.issue_with_ttl(
            "u_ada",
            Some(vec!["news".to_string()]),
            std::time::Duration::from_millis(0),
        );
        let exp_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/_aether/api/v1/subscribe?channels=news&token={expired_tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(exp_res.status(), StatusCode::UNAUTHORIZED);

        // 6. Token minted with empty channels is scoped to "development" and cannot escalate to "news".
        let empty_mint = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_aether/api/v1/subscribe/token")
                    .header(header::AUTHORIZATION, "Bearer tok_ada")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(empty_mint.status(), StatusCode::OK);
        let empty_bytes = axum::body::to_bytes(empty_mint.into_body(), 4096).await.unwrap();
        let empty_json: serde_json::Value = serde_json::from_slice(&empty_bytes).unwrap();
        let dev_tok = empty_json["token"].as_str().expect("dev-scoped token");
        let dev_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/_aether/api/v1/subscribe?token={dev_tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dev_ok.status(), StatusCode::OK);
        let dev_esc = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/_aether/api/v1/subscribe?channels=news&token={dev_tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dev_esc.status(), StatusCode::FORBIDDEN);

        // 7. Session cookie also authenticates subscribe directly.
        let cookie_res = app
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/v1/subscribe?channels=news")
                    .header(header::COOKIE, "ae_sid=sid_grace")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cookie_res.status(), StatusCode::OK);
    }
}
