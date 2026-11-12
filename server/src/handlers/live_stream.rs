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

// Live-Stream SSE Handler for Mobile and Web Hot-Reloading.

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
pub struct LiveStreamQuery {
    pub route: Option<String>,
    pub platform: Option<String>,
    pub client_version: Option<String>,
    pub client_id: Option<String>,
    pub device: Option<String>,
}

use std::sync::Arc;
use std::sync::atomic::Ordering;

struct SseClientGuard {
    client_id: String,
    clients: Arc<std::sync::RwLock<std::collections::HashMap<String, crate::state::ConnectedClientInfo>>>,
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
                        "📡 [SSE Live-Stream Disconnect] Client #{} disconnected: {} ({})",
                        self.client_id, self.device_name, self.platform
                    );
                }
            }
        }
    }
}

pub async fn handle_live_stream(
    Query(query): Query<LiveStreamQuery>,
    headers: HeaderMap,
    State(state): State<ServerState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send + 'static> {
    let platform = query
        .platform
        .or_else(|| {
            headers
                .get("x-aether-platform")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "android".to_string());

    let client_version = query
        .client_version
        .or_else(|| {
            headers
                .get("x-aether-client-version")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "v2".to_string());

    let route = query
        .route
        .unwrap_or_else(crate::config::get_default_route);

    let client_id = query.client_id.clone().unwrap_or_else(|| {
        let num = state.next_sse_counter.fetch_add(1, Ordering::SeqCst);
        format!("live_{}", num)
    });

    let ua_str = headers.get("user-agent").and_then(|h| h.to_str().ok());
    let device_name = crate::handlers::subscribe::resolve_device_name(query.device.as_deref(), ua_str, &platform);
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
        channel: "development".to_string(),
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
        "📡 [SSE Live-Stream Connect] Client #{} connected: platform='{}', device='{}', client_version='{}', route='{}'",
        client_id, platform, device_name, client_version, route
    );

    let initial_payload = serde_json::json!({
        "event": "connected",
        "route": route,
        "platform": platform,
        "client_version": client_version,
        "timestamp": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    });

    let initial_event = Event::default()
        .event("connected")
        .data(initial_payload.to_string());

    let rx = if let Some(ref tx) = state.hot_reload_tx {
        tx.subscribe()
    } else {
        let (dummy_tx, dummy_rx) = tokio::sync::broadcast::channel(1);
        drop(dummy_tx);
        dummy_rx
    };

    let stream_guard = guard.clone();
    let stream = BroadcastStream::new(rx).filter_map(move |result| {
        let _keep_alive = &stream_guard;
        let raw_msg = result.ok()?;
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw_msg) {
            let event_type = json
                .get("event")
                .and_then(|e| e.as_str())
                .unwrap_or("layout_update");
            let event = Event::default()
                .event(event_type)
                .data(raw_msg);
            Some(Ok(event))
        } else {
            let event = Event::default()
                .event("layout_update")
                .data(raw_msg);
            Some(Ok(event))
        }
    });

    let initial_stream = tokio_stream::once(Ok(initial_event));
    let combined_stream = initial_stream.chain(stream);

    Sse::new(combined_stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}
