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

//! App backend for the interactive A2UI Restaurant Finder demo.
//!
//! Embeds [`aether_server_lib::Server`] in-process with a [`LayoutProvider`]
//! backed by [`aether_a2ui_compiler::session::Session`] and mounts
//! `POST /api/a2ui` (plus `/aetherux.protocol.AetherActionService/SubmitAction`
//! for gRPC mobile clients).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use aether_a2ui_compiler::session::{Session, Update};
use aether_a2ui_compiler::{action_message, normalize_route, ActionEnvelope, ACTION_URL};
use aether_common::endpoints::{EndpointsConfig, DEFAULT_GRPC_PATH};
use aether_common::DiagnosticSink;
use aether_server_lib::layout_rust_proto::{FormData, LiteralValue};
use aether_server_lib::protobuf::{Parse as _, Serialize as _};
use aether_server_lib::{LayoutProvider, Mode, ProvidedLayout, RequestParts, Server};
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;

const INITIAL_RESTAURANTS_A2UI: &str = include_str!("../src/restaurants.a2ui.json");
const INITIAL_CONTACT_A2UI: &str = include_str!("../src/contact.a2ui.jsonl");

/// Shared session store keyed by `(session_id, canonical_route)`.
#[derive(Clone, Default)]
pub struct SessionStore {
    sessions: Arc<Mutex<HashMap<(String, String), Session>>>,
    endpoints: Option<EndpointsConfig>,
}

impl SessionStore {
    pub fn new(endpoints: Option<EndpointsConfig>) -> Self {
        Self { sessions: Arc::new(Mutex::new(HashMap::new())), endpoints }
    }

    fn create_initial_session(&self, route: &str, initial_src: &str) -> Session {
        let mut session = Session::new(route).with_action_url(ACTION_URL);
        if let Some(ref ep) = self.endpoints {
            session = session.with_endpoints(ep.clone());
        }
        let mut sink = DiagnosticSink::new();
        let _ = session.push(initial_src, &mut sink);
        session
    }

    fn initial_source_for_route(route: &str) -> Option<&'static str> {
        match route {
            "/restaurants" => Some(INITIAL_RESTAURANTS_A2UI),
            "/contact" => Some(INITIAL_CONTACT_A2UI),
            _ => None,
        }
    }

    pub fn provided_layout(&self, route: &str, session_id: &str) -> Option<ProvidedLayout> {
        let norm_route = normalize_route(route);
        let initial_src = Self::initial_source_for_route(&norm_route)?;
        let mut guard = self.sessions.lock().ok()?;
        let key = (session_id.to_string(), norm_route.clone());
        let session = guard
            .entry(key)
            .or_insert_with(|| self.create_initial_session(&norm_route, initial_src));
        if session.screen_bytes().is_empty() {
            return None;
        }
        let cache_key = format!("{norm_route}:{session_id}:rev{}", session.revision());
        Some(ProvidedLayout::new(session.screen_bytes().to_vec(), cache_key))
    }

    pub fn apply_action(
        &self,
        session_id: &str,
        envelope: &ActionEnvelope,
    ) -> Result<Update, String> {
        let norm_route = normalize_route(&envelope.route);
        let initial_src =
            Self::initial_source_for_route(&norm_route).unwrap_or(INITIAL_RESTAURANTS_A2UI);
        let next_chunk = scripted_agent_reply(envelope)?;
        let mut guard =
            self.sessions.lock().map_err(|_| "session store lock poisoned".to_string())?;
        let key = (session_id.to_string(), norm_route.clone());
        let session = guard
            .entry(key)
            .or_insert_with(|| self.create_initial_session(&norm_route, initial_src));
        let mut sink = DiagnosticSink::new();
        session
            .push(&next_chunk, &mut sink)
            .ok_or_else(|| format!("failed to compile agent reply: {}", sink.to_text()))
    }
}

impl LayoutProvider for SessionStore {
    fn layout(&self, route: &str, req: &RequestParts) -> Option<ProvidedLayout> {
        let session_id = session_id_from_parts(req);
        self.provided_layout(route, &session_id)
    }
}

fn session_id_from_parts(req: &RequestParts) -> String {
    req.header("x-aether-session")
        .or_else(|| req.cookie("aether_session"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string()
}

fn session_id_from_headers(headers: &HeaderMap) -> String {
    if let Some(h) = headers.get("x-aether-session").and_then(|v| v.to_str().ok()) {
        let trimmed = h.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(cookie) = headers.get("cookie").and_then(|v| v.to_str().ok()) {
        for part in cookie.split(';') {
            if let Some((k, v)) = part.trim().split_once('=') {
                if k.trim() == "aether_session" && !v.trim().is_empty() {
                    return v.trim().to_string();
                }
            }
        }
    }
    "default".to_string()
}

/// Scripted Restaurant Finder (and Contact Form) A2UI v1.0 agent.
///
/// Consumes a v1.0 client-to-server `action` message and returns the A2UI v1.0
/// server-to-client messages for the next step of the conversation.
pub fn scripted_agent_reply(envelope: &ActionEnvelope) -> Result<String, String> {
    let parsed: serde_json::Value = serde_json::from_str(&envelope.json)
        .map_err(|e| format!("invalid action envelope JSON: {e}"))?;
    let ctx =
        parsed.pointer("/action/context").and_then(|v| v.as_object()).cloned().unwrap_or_default();

    let str_field = |key: &str, fallback: &str| -> String {
        ctx.get(key)
            .and_then(|v| match v {
                serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| fallback.to_string())
    };

    match envelope.event_name.as_str() {
        "book_restaurant" => {
            let restaurant_name = str_field("restaurantName", "Xi'an Famous Foods");
            let image_url = str_field("imageUrl", "/assets/xian.png");
            let address = str_field("address", "81 St Marks Pl, New York, NY 10003");
            Ok(serde_json::json!([
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "restaurant-list"
                    }
                },
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "booking-form"
                    }
                },
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "confirmation"
                    }
                },
                {
                    "version": "v1.0",
                    "createSurface": {
                        "surfaceId": "booking-form",
                        "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
                        "components": [
                            {"id": "root", "component": "Card", "child": "booking-column"},
                            {"id": "booking-column", "component": "Column", "children": ["booking-title", "restaurant-image", "restaurant-address", "party-size-field", "datetime-field", "dietary-field", "submit-button", "back-button"]},
                            {"id": "booking-title", "component": "Text", "text": {"@call": "formatString", "args": {"value": "## Book a table at ${/restaurantName}"}}},
                            {"id": "restaurant-image", "component": "Image", "variant": "header", "fit": "cover", "url": {"@path": "/imageUrl"}, "description": {"@path": "/restaurantName"}},
                            {"id": "restaurant-address", "component": "Text", "variant": "caption", "text": {"@path": "/address"}},
                            {
                                "id": "party-size-field",
                                "component": "TextField",
                                "label": "Party size",
                                "variant": "number",
                                "value": {"@path": "/partySize"},
                                "checks": [
                                    {"condition": {"@call": "required", "args": {"value": {"@path": "/partySize"}}}, "message": "Party size is required."},
                                    {"condition": {"@call": "numeric", "args": {"value": {"@path": "/partySize"}, "min": 1, "max": 20}}, "message": "Party size must be between 1 and 20."}
                                ]
                            },
                            {
                                "id": "datetime-field",
                                "component": "DateTimeInput",
                                "label": "Date & time",
                                "enableDate": true,
                                "enableTime": true,
                                "value": {"@path": "/reservationTime"},
                                "checks": [
                                    {"condition": {"@call": "required", "args": {"value": {"@path": "/reservationTime"}}}, "message": "Choose a date and time."}
                                ]
                            },
                            {"id": "dietary-field", "component": "TextField", "label": "Dietary requirements", "placeholder": "Allergies or special requests", "variant": "longText", "value": {"@path": "/dietary"}},
                            {
                                "id": "submit-button",
                                "component": "Button",
                                "child": "submit-reservation-text",
                                "variant": "primary",
                                "checks": [
                                    {"condition": {"@call": "required", "args": {"value": {"@path": "/reservationTime"}}}},
                                    {"condition": {"@call": "numeric", "args": {"value": {"@path": "/partySize"}, "min": 1, "max": 20}}}
                                ],
                                "action": {
                                    "event": {
                                        "name": "submit_booking",
                                        "context": {
                                            "restaurantName": {"@path": "/restaurantName"},
                                            "imageUrl": {"@path": "/imageUrl"},
                                            "partySize": {"@path": "/partySize"},
                                            "reservationTime": {"@path": "/reservationTime"},
                                            "dietary": {"@path": "/dietary"}
                                        }
                                    }
                                }
                            },
                            {"id": "submit-reservation-text", "component": "Text", "text": "Submit Reservation"},
                            {
                                "id": "back-button",
                                "component": "Button",
                                "child": "back-button-text",
                                "variant": "borderless",
                                "action": {
                                    "event": {
                                        "name": "new_search",
                                        "context": {}
                                    }
                                }
                            },
                            {"id": "back-button-text", "component": "Text", "text": "Back to restaurants"}
                        ],
                        "dataModel": {
                            "restaurantName": restaurant_name,
                            "address": address,
                            "imageUrl": image_url,
                            "partySize": "2",
                            "reservationTime": "2026-11-14",
                            "dietary": ""
                        }
                    }
                }
            ])
            .to_string())
        }
        "submit_booking" => {
            let restaurant_name = str_field("restaurantName", "Xi'an Famous Foods");
            let image_url = str_field("imageUrl", "/assets/xian.png");
            let party_size = str_field("partySize", "2");
            let reservation_time = str_field("reservationTime", "2026-11-14");
            let dietary = str_field("dietary", "None");
            Ok(serde_json::json!([
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "restaurant-list"
                    }
                },
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "booking-form"
                    }
                },
                {
                    "version": "v1.0",
                    "deleteSurface": {
                        "surfaceId": "confirmation"
                    }
                },
                {
                    "version": "v1.0",
                    "createSurface": {
                        "surfaceId": "confirmation",
                        "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
                        "components": [
                            {"id": "root", "component": "Card", "child": "confirmation-column"},
                            {"id": "confirmation-column", "component": "Column", "children": ["confirm-title", "confirm-image", "divider1", "confirm-details", "divider2", "confirm-dietary", "divider3", "confirm-text", "new-search-button"]},
                            {"id": "confirm-title", "component": "Text", "text": {"@call": "formatString", "args": {"value": "## Booked: ${/restaurantName}"}}},
                            {"id": "confirm-image", "component": "Image", "variant": "header", "fit": "cover", "url": {"@path": "/imageUrl"}},
                            {"id": "divider1", "component": "Divider"},
                            {"id": "confirm-details", "component": "Text", "text": {"@call": "formatString", "args": {"value": "${pluralize(value:${/partySize}, one:'1 guest', other:'${/partySize} guests')} at ${/reservationTime}"}}},
                            {"id": "divider2", "component": "Divider"},
                            {"id": "confirm-dietary", "component": "Text", "text": {"@call": "formatString", "args": {"value": "**Dietary requirements:** ${/dietary}"}}},
                            {"id": "divider3", "component": "Divider"},
                            {"id": "confirm-text", "component": "Text", "text": "##### We look forward to seeing you!"},
                            {
                                "id": "new-search-button",
                                "component": "Button",
                                "child": "new-search-text",
                                "variant": "borderless",
                                "action": {
                                    "event": {
                                        "name": "new_search",
                                        "context": {}
                                    }
                                }
                            },
                            {"id": "new-search-text", "component": "Text", "text": "Find another restaurant"}
                        ],
                        "dataModel": {
                            "restaurantName": restaurant_name,
                            "imageUrl": image_url,
                            "partySize": party_size,
                            "reservationTime": reservation_time,
                            "dietary": dietary
                        }
                    }
                }
            ])
            .to_string())
        }
        "new_search" | "back_to_list" => {
            let mut reset_msgs: Vec<serde_json::Value> = vec![
                serde_json::json!({
                    "version": "v1.0",
                    "deleteSurface": {"surfaceId": "booking-form"}
                }),
                serde_json::json!({
                    "version": "v1.0",
                    "deleteSurface": {"surfaceId": "confirmation"}
                }),
            ];
            let initial_msgs: Vec<serde_json::Value> =
                serde_json::from_str(INITIAL_RESTAURANTS_A2UI)
                    .map_err(|e| format!("invalid initial restaurants JSON: {e}"))?;
            reset_msgs.extend(initial_msgs);
            Ok(serde_json::Value::Array(reset_msgs).to_string())
        }
        "submitContactForm" => {
            let contact_obj = ctx.get("contact").and_then(|v| v.as_object());
            let first = contact_obj
                .and_then(|o| o.get("firstName"))
                .and_then(|v| v.as_str())
                .unwrap_or("Ada");
            let last = contact_obj
                .and_then(|o| o.get("lastName"))
                .and_then(|v| v.as_str())
                .unwrap_or("Lovelace");
            let email = contact_obj
                .and_then(|o| o.get("email"))
                .and_then(|v| v.as_str())
                .unwrap_or("ada@example.com");
            Ok(serde_json::json!([
                {
                    "version": "v1.0",
                    "deleteSurface": {"surfaceId": "contact_form"}
                },
                {
                    "version": "v1.0",
                    "createSurface": {
                        "surfaceId": "contact_confirmation",
                        "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
                        "components": [
                            {"id": "root", "component": "Card", "child": "col"},
                            {"id": "col", "component": "Column", "children": ["heading", "summary"]},
                            {"id": "heading", "component": "Text", "text": "## Message received"},
                            {"id": "summary", "component": "Text", "text": {"@call": "formatString", "args": {"value": "Thanks, ${/firstName} ${/lastName}! We will reply to ${/email}."}}}
                        ],
                        "dataModel": {
                            "firstName": first,
                            "lastName": last,
                            "email": email
                        }
                    }
                }
            ])
            .to_string())
        }
        other => Err(format!("unknown A2UI event '{other}'")),
    }
}

fn literal_to_json(
    lit: aether_server_lib::layout_rust_proto::LiteralValueView<'_>,
) -> serde_json::Value {
    if lit.has_string_value() {
        serde_json::Value::String(lit.string_value().to_str().unwrap_or_default().to_string())
    } else if lit.has_bool_value() {
        serde_json::Value::Bool(lit.bool_value())
    } else if lit.has_int_value() {
        serde_json::json!(lit.int_value())
    } else if lit.has_double_value() {
        serde_json::json!(lit.double_value())
    } else if lit.has_list_value() {
        let items: Vec<serde_json::Value> =
            lit.list_value().items().iter().map(literal_to_json).collect();
        serde_json::Value::Array(items)
    } else if lit.has_struct_value() {
        let mut map = serde_json::Map::new();
        for (k, v) in lit.struct_value().fields().iter() {
            map.insert(k.to_str().unwrap_or_default().to_string(), literal_to_json(v));
        }
        serde_json::Value::Object(map)
    } else {
        serde_json::Value::Null
    }
}

fn decode_action_request(headers: &HeaderMap, body: &[u8]) -> Result<ActionEnvelope, String> {
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let is_grpc = ct.starts_with("application/grpc");
    let is_proto = is_grpc
        || ct.starts_with("application/x-protobuf")
        || ct.starts_with("application/octet-stream");

    if is_proto || (!body.is_empty() && body[0] != b'{' && !body.contains(&b'=')) {
        let payload = if body.len() >= 5 && (is_grpc || body[0] == 0) {
            let declared_len = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
            if 5 + declared_len <= body.len() {
                &body[5..5 + declared_len]
            } else {
                body
            }
        } else {
            body
        };
        let form = FormData::parse(payload)
            .map_err(|e| format!("failed to parse FormData protobuf: {e:?}"))?;
        let mut map = serde_json::Map::new();
        for (k, v) in form.fields().iter() {
            let key = k.to_str().unwrap_or_default().to_string();
            map.insert(key, literal_to_json(v));
        }
        let json_str = serde_json::Value::Object(map).to_string();
        return action_message(&json_str);
    }

    let body_str =
        std::str::from_utf8(body).map_err(|_| "action request body is not UTF-8".to_string())?;
    action_message(body_str)
}

fn encode_grpc_action_response(action_bytes: &[u8], is_grpc_web: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + action_bytes.len() + 32);
    out.push(0);
    out.extend_from_slice(&(action_bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(action_bytes);
    if is_grpc_web {
        let trailer = b"grpc-status: 0\r\n";
        out.push(0x80);
        out.extend_from_slice(&(trailer.len() as u32).to_be_bytes());
        out.extend_from_slice(trailer);
    }
    out
}

fn encode_grpc_error_response(message: &str, is_grpc_web: bool) -> Response {
    let clean_msg: String = message.chars().filter(|&c| c >= ' ' && c != '\x7f').collect();
    let resp_ct = if is_grpc_web { "application/grpc-web+proto" } else { "application/grpc+proto" };
    let mut body = Vec::new();
    if is_grpc_web {
        let trailer = format!("grpc-status: 3\r\ngrpc-message: {clean_msg}\r\n");
        body.push(0x80);
        body.extend_from_slice(&(trailer.len() as u32).to_be_bytes());
        body.extend_from_slice(trailer.as_bytes());
    }
    (
        StatusCode::OK,
        [
            (axum::http::header::CONTENT_TYPE, resp_ct.to_string()),
            (axum::http::HeaderName::from_static("grpc-status"), "3".to_string()),
            (axum::http::HeaderName::from_static("grpc-message"), clean_msg),
        ],
        Body::from(body),
    )
        .into_response()
}

#[derive(Clone)]
struct AppState {
    store: SessionStore,
    aether: Server,
}

async fn handle_a2ui_action(
    State(app_state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let store = &app_state.store;
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let accept =
        headers.get("accept").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let is_grpc = ct.starts_with("application/grpc");
    let is_grpc_web = ct.starts_with("application/grpc-web");
    let wants_proto =
        accept.contains("application/x-protobuf") || accept.contains("application/octet-stream");

    let envelope = match decode_action_request(&headers, &body) {
        Ok(env) => env,
        Err(err) => {
            if is_grpc {
                return encode_grpc_error_response(&err, is_grpc_web);
            }
            return (
                StatusCode::BAD_REQUEST,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                serde_json::json!({ "error": err }).to_string(),
            )
                .into_response();
        }
    };

    let session_id = session_id_from_headers(&headers);
    let update = match store.apply_action(&session_id, &envelope) {
        Ok(u) => u,
        Err(err) => {
            if is_grpc {
                return encode_grpc_error_response(&err, is_grpc_web);
            }
            return (
                StatusCode::BAD_REQUEST,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                serde_json::json!({ "error": err }).to_string(),
            )
                .into_response();
        }
    };

    if is_grpc {
        let action_resp = update.action_response();
        let bytes = action_resp.serialize().map(|b| b.to_vec()).unwrap_or_default();
        let framed = encode_grpc_action_response(&bytes, is_grpc_web);
        let resp_ct =
            if is_grpc_web { "application/grpc-web+proto" } else { "application/grpc+proto" };
        return (
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, resp_ct),
                (axum::http::HeaderName::from_static("grpc-status"), "0"),
            ],
            Body::from(framed),
        )
            .into_response();
    }

    if wants_proto {
        let action_resp = update.action_response();
        let bytes = action_resp.serialize().map(|b| b.to_vec()).unwrap_or_default();
        return (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "application/x-protobuf")],
            Body::from(bytes),
        )
            .into_response();
    }

    let norm_route = normalize_route(&envelope.route);
    let mut resp_map = serde_json::Map::new();
    let mut ops = Vec::new();
    for op in update.state_delta.operations() {
        let verb = match op.op() {
            aether_server_lib::layout_rust_proto::PatchOpType::PatchOpAdd => "add",
            aether_server_lib::layout_rust_proto::PatchOpType::PatchOpRemove => "remove",
            aether_server_lib::layout_rust_proto::PatchOpType::PatchOpMove => "move",
            _ => "replace",
        };
        let path = op.state_path().to_str().unwrap_or("");
        if !path.is_empty() {
            let mut op_obj = serde_json::Map::new();
            op_obj.insert("op".to_string(), serde_json::Value::String(verb.to_string()));
            op_obj.insert("state_path".to_string(), serde_json::Value::String(path.to_string()));
            if op.has_value() {
                op_obj.insert("value".to_string(), literal_to_json(op.value()));
            }
            ops.push(serde_json::Value::Object(op_obj));
        }
    }
    if !ops.is_empty() {
        resp_map.insert("state_delta".to_string(), serde_json::json!({ "operations": ops }));
    }
    if !update.tree_patches.patches().is_empty() {
        if let Ok(web_patches) =
            app_state.aether.web_patches_json(&norm_route, &update.tree_patches)
        {
            if let Some(proto_b64) = web_patches.get("tree_patches_proto").cloned() {
                resp_map.insert("tree_patches_proto".to_string(), proto_b64);
            }
            resp_map.insert("tree_patches".to_string(), web_patches);
        }
    }

    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        serde_json::Value::Object(resp_map).to_string(),
    )
        .into_response()
}

/// Builds the combined Axum router for the app: `/api/a2ui` and
/// `/aetherux.protocol.AetherActionService/SubmitAction` handled by the app's
/// session store, merged with [`Server::router`] for SSR HTML, `.pb` layouts,
/// styles, and static assets.
pub fn build_app_router(app_root: &Path, mode: Mode) -> Result<Router, String> {
    let config_path = app_root.join("aether_app_config.json");
    let endpoints = std::fs::read_to_string(&config_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| EndpointsConfig::from_app_config(&v).ok());

    let store = SessionStore::new(endpoints);
    let aether = Server::builder(app_root)
        .mode(mode)
        .layout_provider(store.clone())
        .build()
        .map_err(|e| e.to_string())?;

    let api_router = Router::new()
        .route(ACTION_URL, post(handle_a2ui_action))
        .route(DEFAULT_GRPC_PATH, post(handle_a2ui_action))
        .with_state(AppState { store, aether: aether.clone() });

    Ok(api_router.merge(aether.router()))
}

pub fn resolve_app_root() -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if args[i] == "--app-root" && i + 1 < args.len() {
            return PathBuf::from(&args[i + 1]);
        }
    }
    if let Ok(env_root) = std::env::var("AETHER_ROOT") {
        let p = PathBuf::from(env_root);
        if p.join("aether_app_config.json").exists() {
            return p;
        }
    }
    if let (Ok(srcdir), Ok(rel)) = (std::env::var("TEST_SRCDIR"), std::env::var("A2UI_APP_ROOT")) {
        let root = PathBuf::from(srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            let cand = root.join(ws).join(&rel);
            if cand.exists() {
                return cand;
            }
        }
        let cand = root.join(&rel);
        if cand.exists() {
            return cand;
        }
    }
    if let (Ok(bwd), Ok(rel)) =
        (std::env::var("BUILD_WORKSPACE_DIRECTORY"), std::env::var("A2UI_APP_ROOT"))
    {
        let cand = PathBuf::from(bwd).join(rel);
        if cand.exists() {
            return cand;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[tokio::main]
async fn main() {
    let app_root = resolve_app_root();
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .or_else(|| std::env::var("PORT").ok().and_then(|p| p.parse().ok()))
        .unwrap_or(8090);
    let mode =
        if args.iter().any(|a| a == "--production") { Mode::Production } else { Mode::Development };

    let router = build_app_router(&app_root, mode).unwrap_or_else(|e| {
        panic!("Failed to initialize A2UI app server at {}: {e}", app_root.display());
    });

    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| {
        panic!("Failed to bind {addr}: {e}");
    });
    println!(
        "🍽️  [A2UI Restaurant Finder] Listening on http://{addr} (root: {})",
        app_root.display()
    );
    axum::serve(listener, router).await.expect("serve");
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_server_lib::layout_rust_proto::{ActionResponse, LayoutResponse, UIScreen};
    use tower::ServiceExt;

    fn test_router() -> Router {
        let app_root = resolve_app_root();
        build_app_router(&app_root, Mode::Development).expect("build_app_router")
    }

    #[tokio::test]
    async fn initial_restaurants_layout_renders_html_and_pb() {
        let app = test_router();

        // 1. Web SSR HTML response.
        let html_resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/restaurants")
                    .header("accept", "text/html")
                    .header("x-aether-session", "sess-initial")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(html_resp.status(), StatusCode::OK);
        let html = String::from_utf8_lossy(
            &axum::body::to_bytes(html_resp.into_body(), 2 * 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(
            html.contains("Top Chinese Restaurants in New York"),
            "SSR HTML should render restaurant list title"
        );
        assert!(
            html.contains("/api/a2ui"),
            "SSR HTML should embed allowlisted /api/a2ui action endpoint"
        );

        // 2. Native `.pb` LayoutResponse.
        let pb_resp = app
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/restaurants.pb")
                    .header("accept", "application/x-protobuf")
                    .header("x-aether-session", "sess-initial")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pb_resp.status(), StatusCode::OK);
        let pb_bytes = axum::body::to_bytes(pb_resp.into_body(), 2 * 1024 * 1024).await.unwrap();
        let decoded = LayoutResponse::parse(&pb_bytes).expect("parse LayoutResponse");
        let screen = UIScreen::parse(decoded.visual_tree()).expect("parse UIScreen");
        assert_eq!(screen.screen_id().to_str().unwrap_or_default(), "/restaurants");
    }

    #[tokio::test]
    async fn web_reload_on_action_transitions_booking_and_confirmation() {
        let app = test_router();
        let session = "sess-web-flow";

        // Step 1: Click "Book Now" on Mott 32 -> POST /api/a2ui returns `{}`.
        let book_resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/a2ui")
                    .header("content-type", "application/json")
                    .header("x-aether-session", session)
                    .body(Body::from(
                        serde_json::json!({
                            "__a2ui_route": "/restaurants",
                            "__a2ui_surface": "restaurant-list",
                            "__a2ui_event": "book_restaurant",
                            "__a2ui_source": "template-book-button",
                            "restaurantName": "Mott 32",
                            "imageUrl": "/assets/mott32.png",
                            "address": "111 W 57th St, New York, NY 10019"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(book_resp.status(), StatusCode::OK);
        let book_body = axum::body::to_bytes(book_resp.into_body(), 256 * 1024).await.unwrap();
        let book_json: serde_json::Value =
            serde_json::from_slice(&book_body).expect("JSON action response");
        assert!(
            book_json["tree_patches"]["patches"].as_array().is_some_and(|a| !a.is_empty()),
            "JSON action response must carry web tree_patches bundle"
        );
        assert!(
            book_json["tree_patches_proto"].as_str().is_some_and(|s| !s.is_empty()),
            "JSON action response must carry base64 tree_patches_proto for Android/iOS"
        );

        // Reload `/restaurants` (simulating web replace-navigate) -> booking form for Mott 32.
        let booking_page = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/restaurants")
                    .header("accept", "text/html")
                    .header("x-aether-session", session)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(booking_page.status(), StatusCode::OK);
        let booking_html = String::from_utf8_lossy(
            &axum::body::to_bytes(booking_page.into_body(), 2 * 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(
            booking_html.contains("Book a table at Mott 32") || booking_html.contains("Mott 32"),
            "booking surface should show Mott 32, got: {booking_html}"
        );
        assert!(
            booking_html.contains("Submit Reservation"),
            "booking surface should contain Submit Reservation button"
        );

        // Step 2: Submit reservation -> POST /api/a2ui transitions to confirmation surface.
        let submit_resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/a2ui")
                    .header("content-type", "application/json")
                    .header("x-aether-session", session)
                    .body(Body::from(
                        serde_json::json!({
                            "__a2ui_route": "/restaurants",
                            "__a2ui_surface": "booking-form",
                            "__a2ui_event": "submit_booking",
                            "__a2ui_source": "submit-button",
                            "restaurantName": "Mott 32",
                            "imageUrl": "/assets/mott32.png",
                            "partySize": "4",
                            "reservationTime": "2026-11-14T19:30",
                            "dietary": "No peanuts"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(submit_resp.status(), StatusCode::OK);

        let confirm_page = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/restaurants")
                    .header("accept", "text/html")
                    .header("x-aether-session", session)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(confirm_page.status(), StatusCode::OK);
        let confirm_html = String::from_utf8_lossy(
            &axum::body::to_bytes(confirm_page.into_body(), 2 * 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(
            confirm_html.contains("Booked: Mott 32") || confirm_html.contains("Mott 32"),
            "confirmation surface should show Mott 32"
        );
        assert!(
            confirm_html.contains("No peanuts"),
            "confirmation surface should show dietary notes"
        );
        assert!(
            confirm_html.contains("Find another restaurant"),
            "confirmation surface should show Find another restaurant button"
        );

        // Step 3: Click "Find another restaurant" -> returns to restaurant list.
        let reset_resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/a2ui")
                    .header("content-type", "application/json")
                    .header("x-aether-session", session)
                    .body(Body::from(
                        serde_json::json!({
                            "__a2ui_route": "/restaurants",
                            "__a2ui_surface": "confirmation",
                            "__a2ui_event": "new_search",
                            "__a2ui_source": "new-search-button"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reset_resp.status(), StatusCode::OK);

        let list_page = app
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/restaurants")
                    .header("accept", "text/html")
                    .header("x-aether-session", session)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let list_html = String::from_utf8_lossy(
            &axum::body::to_bytes(list_page.into_body(), 2 * 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(list_html.contains("Top Chinese Restaurants in New York"));
    }

    #[tokio::test]
    async fn mobile_protobuf_and_grpc_actions_return_tree_patches_and_state_delta() {
        let app = test_router();

        // 1. Direct protobuf negotiation on `/api/a2ui`.
        let pb_resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/a2ui")
                    .header("content-type", "application/json")
                    .header("accept", "application/x-protobuf")
                    .header("x-aether-session", "sess-mobile-pb")
                    .body(Body::from(
                        serde_json::json!({
                            "__a2ui_route": "/restaurants",
                            "__a2ui_surface": "restaurant-list",
                            "__a2ui_event": "book_restaurant",
                            "__a2ui_source": "template-book-button",
                            "restaurantName": "Han Dynasty",
                            "imageUrl": "/assets/handynasty.png",
                            "address": "90 3rd Ave, New York, NY 10003"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pb_resp.status(), StatusCode::OK);
        let pb_bytes = axum::body::to_bytes(pb_resp.into_body(), 512 * 1024).await.unwrap();
        let action_resp = ActionResponse::parse(&pb_bytes).expect("parse ActionResponse");
        assert!(
            action_resp.has_tree_patches() && !action_resp.tree_patches().patches().is_empty(),
            "mobile ActionResponse must carry tree_patches"
        );
        assert!(
            action_resp.has_state_delta() && !action_resp.state_delta().operations().is_empty(),
            "mobile ActionResponse must carry state_delta"
        );

        // 2. gRPC `AetherActionService.SubmitAction` with length-prefixed `FormData`.
        let mut form = FormData::new();
        form.set_action("/api/a2ui");
        {
            let mut fields = form.fields_mut();
            for (k, v) in [
                ("__a2ui_route", "/restaurants"),
                ("__a2ui_surface", "restaurant-list"),
                ("__a2ui_event", "book_restaurant"),
                ("__a2ui_source", "template-book-button"),
                ("restaurantName", "RedFarm"),
            ] {
                let mut lv = LiteralValue::new();
                lv.set_string_value(v);
                fields.insert(k, lv);
            }
        }
        let form_bytes = form.serialize().expect("serialize FormData");
        let mut grpc_req_body = Vec::with_capacity(5 + form_bytes.len());
        grpc_req_body.push(0);
        grpc_req_body.extend_from_slice(&(form_bytes.len() as u32).to_be_bytes());
        grpc_req_body.extend_from_slice(&form_bytes);

        let grpc_resp = app
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(DEFAULT_GRPC_PATH)
                    .header("content-type", "application/grpc+proto")
                    .header("x-aether-session", "sess-mobile-grpc")
                    .body(Body::from(grpc_req_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(grpc_resp.status(), StatusCode::OK);
        assert_eq!(grpc_resp.headers().get("grpc-status").and_then(|v| v.to_str().ok()), Some("0"));
        let grpc_body = axum::body::to_bytes(grpc_resp.into_body(), 512 * 1024).await.unwrap();
        assert!(grpc_body.len() > 5);
        assert_eq!(grpc_body[0], 0);
        let msg_len =
            u32::from_be_bytes([grpc_body[1], grpc_body[2], grpc_body[3], grpc_body[4]]) as usize;
        let grpc_action =
            ActionResponse::parse(&grpc_body[5..5 + msg_len]).expect("parse gRPC ActionResponse");
        assert!(
            grpc_action.has_tree_patches() && !grpc_action.tree_patches().patches().is_empty(),
            "gRPC ActionResponse must carry tree_patches"
        );
    }

    #[tokio::test]
    async fn index_landing_page_uses_column_layout_and_has_no_diagnostics() {
        let app = test_router();
        let resp = app
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/")
                    .header("accept", "text/html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let html = String::from_utf8_lossy(
            &axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(
            !html.contains(r#"class="ae-box""#),
            "index page must not stack interactive buttons inside an overlay Box"
        );
        assert!(html.contains(r#"ae-to="/restaurants""#), "missing /restaurants navigation button");
        assert!(html.contains(r#"ae-to="/contact""#), "missing /contact navigation button");
        assert!(
            html.contains(r#"ae-to="/restaurants/booking""#),
            "missing /restaurants/booking navigation button"
        );
        assert!(
            html.contains(r#"ae-to="/restaurants/confirmation""#),
            "missing /restaurants/confirmation navigation button"
        );
        assert!(
            html.contains("@layer theme") && html.contains("button:where(:not(.ae-switch"),
            "app must bundle src/styles/theme.css and theme.web.css so A2UI buttons are styled"
        );

        // The bundler omits `index.diagnostics.json` when a route is completely clean.
        let diag_path = resolve_app_root().join("dist/index.diagnostics.json");
        if diag_path.exists() {
            let raw = std::fs::read_to_string(&diag_path).expect("read index.diagnostics.json");
            let diag: serde_json::Value =
                serde_json::from_str(&raw).expect("parse index.diagnostics.json");
            assert_eq!(diag["total_errors"].as_u64(), Some(0), "index errors: {diag}");
            assert_eq!(diag["total_warnings"].as_u64(), Some(0), "index warnings: {diag}");
            assert_eq!(diag["total_suggestions"].as_u64(), Some(0), "index suggestions: {diag}");
        }
    }
}
