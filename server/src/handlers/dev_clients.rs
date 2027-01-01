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

//! Development client tracking: polling leases, heartbeats and the connected-clients API.

use super::*;

pub fn extract_remote_addr(headers: &axum::http::HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .or_else(|| {
            headers.get("x-real-ip").and_then(|h| h.to_str().ok()).map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

pub const POLLING_LEASE_TTL_SECS: u64 = 4;

pub fn touch_polling_client(
    state: &ServerState,
    client_id: String,
    platform: String,
    device_name: String,
    remote_addr: String,
    route: String,
    client_version: String,
    channel: String,
) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    if let Ok(mut map) = state.connected_clients.write() {
        if let Some(existing) = map.get_mut(&client_id) {
            existing.last_seen_at = now;
            existing.route = route;
            existing.transport = crate::state::TransportMode::Polling;
        } else {
            println!(
                "📡 [Client Connect] {} ({}) connected via Polling (Proxy Fallback) from {}",
                device_name, platform, remote_addr
            );
            map.insert(
                client_id.clone(),
                crate::state::ConnectedClientInfo {
                    id: client_id,
                    transport: crate::state::TransportMode::Polling,
                    platform,
                    client_version,
                    device_name,
                    remote_addr,
                    route,
                    connected_at: now,
                    last_seen_at: now,
                    channel,
                },
            );
        }
    }
}

#[derive(serde::Deserialize, Debug, Default)]
pub struct DisconnectQuery {
    pub client_id: Option<String>,
}

pub(super) async fn handle_dev_disconnect(
    headers: axum::http::HeaderMap,
    Query(query): Query<DisconnectQuery>,
    State(state): State<ServerState>,
) -> axum::response::Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/disconnect").await
    {
        return resp;
    }
    if let Some(cid) = query.client_id {
        if let Ok(mut map) = state.connected_clients.write() {
            if let Some(c) = map.remove(&cid) {
                println!(
                    "📡 [Client Disconnect] {} ({}) closed tab (explicit disconnect)",
                    c.device_name, c.platform
                );
            }
        }
    }
    ([(axum::http::header::CACHE_CONTROL, "no-cache, no-store")], axum::http::StatusCode::OK)
        .into_response()
}

#[derive(serde::Deserialize, Debug, Default)]
pub struct HeartbeatQuery {
    pub client_id: Option<String>,
    pub platform: Option<String>,
    pub device: Option<String>,
    pub route: Option<String>,
}

pub(super) async fn handle_dev_heartbeat(
    Query(query): Query<HeartbeatQuery>,
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> axum::response::Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/heartbeat").await
    {
        return resp;
    }
    let client_id = query.client_id.unwrap_or_else(|| "web_client".to_string());
    let platform = query.platform.unwrap_or_else(|| "web".to_string());
    let ua = headers.get("user-agent").and_then(|h| h.to_str().ok());
    let device = subscribe::resolve_device_name(query.device.as_deref(), ua, &platform);
    let remote_addr = extract_remote_addr(&headers);
    let route = query.route.unwrap_or_else(|| "/".to_string());

    touch_polling_client(
        &state,
        client_id,
        platform,
        device,
        remote_addr,
        route,
        "v2".to_string(),
        "development".to_string(),
    );

    let resp = serde_json::json!({
        "status": "ok",
        "lease_ttl_secs": POLLING_LEASE_TTL_SECS,
    });
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/json"),
            (axum::http::header::CACHE_CONTROL, "no-cache, no-store"),
        ],
        resp.to_string(),
    )
        .into_response()
}

#[derive(serde::Serialize)]
pub struct DevClientsResponse {
    pub status: String,
    /// The dev server's run token (`X-Aether-Token`); absent outside development.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing_token: Option<String>,
    pub total_clients: usize,
    pub transports: DevTransportsSummary,
    pub summary: DevClientsSummary,
    pub clients: Vec<DevClientItem>,
}

#[derive(serde::Serialize)]
pub struct DevTransportsSummary {
    pub sse: usize,
    pub polling: usize,
}

#[derive(serde::Serialize)]
pub struct DevClientsSummary {
    pub android: usize,
    pub ios: usize,
    pub web: usize,
    pub studio: usize,
    pub other: usize,
}

#[derive(serde::Serialize)]
pub struct DevClientItem {
    pub id: String,
    pub transport: String,
    pub platform: String,
    pub device_name: String,
    pub remote_addr: String,
    pub route: String,
    pub client_version: String,
    pub uptime_seconds: u64,
}

pub(super) async fn handle_connected_clients_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> axum::response::Response {
    if let Err(resp) =
        super::require_dev_endpoint_access(&state, &headers, "/_aether/api/dev/clients").await
    {
        return resp;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut clients_map = state.connected_clients.write().unwrap();

    // 1. Prune expired polling clients
    clients_map.retain(|_, client| {
        if client.transport == crate::state::TransportMode::Polling {
            let is_alive = now.saturating_sub(client.last_seen_at) <= POLLING_LEASE_TTL_SECS;
            if !is_alive {
                println!(
                    "📡 [Polling Lease Expired] Client disconnected: {} ({}) [last seen {}s ago]",
                    client.device_name,
                    client.platform,
                    now.saturating_sub(client.last_seen_at)
                );
            }
            is_alive
        } else {
            true
        }
    });

    // 2. Build summary & breakdown
    let mut sse_count = 0;
    let mut polling_count = 0;
    let mut android = 0;
    let mut ios = 0;
    let mut web = 0;
    let mut studio = 0;
    let mut other = 0;

    let mut items = Vec::new();
    for c in clients_map.values() {
        match c.transport {
            crate::state::TransportMode::Sse => sse_count += 1,
            crate::state::TransportMode::Polling => polling_count += 1,
        }
        match c.platform.as_str() {
            "android" => android += 1,
            "ios" => ios += 1,
            "web" => web += 1,
            "studio" => studio += 1,
            _ => other += 1,
        }
        items.push(DevClientItem {
            id: c.id.clone(),
            transport: format!("{:?}", c.transport).to_lowercase(),
            platform: c.platform.clone(),
            device_name: c.device_name.clone(),
            remote_addr: c.remote_addr.clone(),
            route: c.route.clone(),
            client_version: c.client_version.clone(),
            uptime_seconds: now.saturating_sub(c.connected_at),
        });
    }

    items.sort_by(|a, b| a.id.cmp(&b.id));

    let resp = DevClientsResponse {
        status: "ok".to_string(),
        pairing_token: crate::state::dev_pairing_token(&state).map(str::to_string),
        total_clients: items.len(),
        transports: DevTransportsSummary { sse: sse_count, polling: polling_count },
        summary: DevClientsSummary { android, ios, web, studio, other },
        clients: items,
    };

    (
        [
            (axum::http::header::CONTENT_TYPE, "application/json"),
            (axum::http::header::CACHE_CONTROL, "no-cache, no-store"),
        ],
        serde_json::to_string(&resp).unwrap(),
    )
        .into_response()
}
