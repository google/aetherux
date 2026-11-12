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

//! Dev-server mock resource endpoint:
//! `GET /_aether/api/v1/resources/{resource_id}?route=&cursor=&pageSize=`.
//!
//! Pages a list out of a route's mock data (`<route>.mock.json`, see
//! `crate::dynamic_state`) so `ResourceSpec` pagination can be exercised
//! without a backend. The list is the mock value under the key
//! `resource_id` (a top-level key, else a dotted path such as `feed.items`);
//! when that value is an object, its first array among `items`, `data`,
//! `results` is used.
//!
//! One page is `{"items": [...], "nextCursor": "<offset>"}`, with
//! `nextCursor` omitted on the last page. The cursor is the offset of the
//! page's first item (`cursor=` defaults to 0, `pageSize=` to
//! [`DEFAULT_PAGE_SIZE`]).
//!
//! Encoding follows `Accept` ([`super::negotiate::response_encoding`]):
//!
//! * JSON clients (web) get the page as `application/json`.
//! * Protobuf clients (Android / iOS) get an `application/x-protobuf` `LayoutResponse` whose
//!   `state_delta` is `aether_literal_json::resource_state_delta(page, resource_id, append_key,
//!   cursor_key)`, the exact inverse of the core's JSON resource rules, so both encodings produce
//!   the same client state. `append_key` / `cursor_key` come from the `appendKey` / `cursorKey`
//!   query parameters, else from the route's compiled `Resource` of that id when the route's screen
//!   is cached.
//!
//! Every 200 carries a strong `ETag` over the response bytes (so it differs
//! per encoding; `Vary: Accept`), and a matching `If-None-Match` is answered
//! with `304 Not Modified`.

use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use protobuf::Parse as _;
use serde::Deserialize;

use super::negotiate::{response_encoding, BodyEncoding};
use crate::handlers::Query;
use crate::state::ServerState;

/// URL prefix of the endpoint; the resource id is the final path segment.
pub const RESOURCES_PATH_PREFIX: &str = "/_aether/api/v1/resources/";
/// Page size when the request names none.
pub const DEFAULT_PAGE_SIZE: usize = 20;
/// Largest page size served.
pub const MAX_PAGE_SIZE: usize = 500;

const PROTOBUF_CONTENT_TYPE: &str = "application/x-protobuf";
const JSON_CONTENT_TYPE: &str = "application/json";

#[derive(Deserialize, Default, Clone, Debug)]
pub struct ResourceQuery {
    /// The route whose mock data holds the list.
    #[serde(default)]
    pub route: String,
    /// Offset of the page's first item (a previous page's `nextCursor`).
    pub cursor: Option<String>,
    #[serde(rename = "pageSize", alias = "page_size", alias = "limit")]
    pub page_size: Option<String>,
    /// `ResourceSpec.append_key` for protobuf encoding.
    #[serde(rename = "appendKey", alias = "append_key")]
    pub append_key: Option<String>,
    /// `ResourceSpec.cursor_key` for protobuf encoding.
    #[serde(rename = "cursorKey", alias = "cursor_key")]
    pub cursor_key: Option<String>,
}

/// The list `resource_id` names in a route's mock data, if any.
pub fn mock_resource_list<'a>(
    mock: &'a serde_json::Value,
    resource_id: &str,
) -> Option<&'a Vec<serde_json::Value>> {
    let obj = mock.as_object()?;
    let value = obj.get(resource_id).or_else(|| {
        let mut cur = mock;
        for part in resource_id.split('.') {
            cur = cur.as_object()?.get(part)?;
        }
        Some(cur)
    })?;
    match value {
        serde_json::Value::Array(items) => Some(items),
        serde_json::Value::Object(map) => ["items", "data", "results"]
            .into_iter()
            .find_map(|k| map.get(k).and_then(|v| v.as_array())),
        _ => None,
    }
}

/// One page of `items` starting at `offset`: `{"items": [...]}` plus
/// `"nextCursor": "<next offset>"` unless it is the last page.
pub fn page_body(
    items: &[serde_json::Value],
    offset: usize,
    page_size: usize,
) -> serde_json::Value {
    let start = offset.min(items.len());
    let end = start.saturating_add(page_size).min(items.len());
    let mut body = serde_json::Map::new();
    body.insert("items".to_string(), serde_json::Value::Array(items[start..end].to_vec()));
    if end < items.len() {
        body.insert("nextCursor".to_string(), serde_json::Value::String(end.to_string()));
    }
    serde_json::Value::Object(body)
}

/// The strong `ETag` of a response body.
pub fn resource_etag(bytes: &[u8]) -> String {
    format!("\"res-{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(bytes))
}

/// Whether `If-None-Match` names `etag` (or is `*`). Comparison is the weak
/// one `If-None-Match` specifies: a `W/` prefix is ignored.
fn if_none_match_hits(headers: &HeaderMap, etag: &str) -> bool {
    let bare = etag.trim_matches('"');
    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim())
        .any(|t| t == "*" || t.trim_start_matches("W/").trim_matches('"') == bare)
}

/// `(append_key, cursor_key)` of the compiled `Resource` `resource_id` on
/// `route`'s cached screen, when the route has been compiled.
fn compiled_resource_keys(route: &str, resource_id: &str) -> Option<(String, String)> {
    let stem = crate::config::strip_base_path(route).trim_start_matches('/');
    let stem = stem.strip_suffix(".tsx").or_else(|| stem.strip_suffix(".kt")).unwrap_or(stem);
    let entry = {
        let guard = crate::jit::SCREEN_CACHE.read().ok()?;
        let map = guard.as_ref()?;
        map.get(stem).or_else(|| map.get(&format!("/{stem}"))).cloned()?
    };
    let screen = layout_rust_proto::UIScreen::parse(entry.layout_response.visual_tree()).ok()?;
    let found =
        screen.resources().iter().find(|r| r.id().to_str().ok() == Some(resource_id)).map(|r| {
            (
                r.append_key().to_str().unwrap_or_default().to_string(),
                r.cursor_key().to_str().unwrap_or_default().to_string(),
            )
        });
    found
}

fn error_response(status: StatusCode, message: String) -> Response {
    let body = serde_json::json!({ "error": message });
    (status, [(CONTENT_TYPE, JSON_CONTENT_TYPE)], body.to_string()).into_response()
}

fn parse_usize(raw: Option<&str>, name: &str, default: usize) -> Result<usize, Response> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(default),
        Some(s) => s.parse::<usize>().map_err(|_| {
            error_response(
                StatusCode::BAD_REQUEST,
                format!("{name} must be a non-negative integer"),
            )
        }),
    }
}

pub async fn handle_resource_request(
    headers: HeaderMap,
    Path(resource_id): Path<String>,
    Query(query): Query<ResourceQuery>,
    State(state): State<ServerState>,
) -> Response {
    let route = if query.route.trim().is_empty() {
        crate::config::get_default_route()
    } else {
        query.route.clone()
    };
    let app_cfg = crate::config::get_cached_app_config();
    let auth_seed_opt =
        if let Some(authenticator) = crate::auth::resolve_authenticator(&state, &app_cfg) {
            match crate::auth::authenticate_for_route(
                authenticator.as_ref(),
                &headers,
                &app_cfg,
                &route,
            )
            .await
            {
                Ok(seed) => Some(seed),
                Err(err) => return crate::auth::auth_error_response(&route, &err),
            }
        } else {
            None
        };
    let offset = match parse_usize(query.cursor.as_deref(), "cursor", 0) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let page_size = match parse_usize(query.page_size.as_deref(), "pageSize", DEFAULT_PAGE_SIZE) {
        Ok(0) => {
            return error_response(StatusCode::BAD_REQUEST, "pageSize must be positive".into())
        }
        Ok(v) => v.min(MAX_PAGE_SIZE),
        Err(resp) => return resp,
    };

    let mock = crate::dynamic_state::load_mock_data_for_route_value(&state, &route);
    let Some(items) = mock_resource_list(&mock, &resource_id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("no list '{resource_id}' in the mock data of route '{route}'"),
        );
    };
    let body = page_body(items, offset, page_size);

    let (content_type, bytes) = match response_encoding(&headers) {
        BodyEncoding::Json => (JSON_CONTENT_TYPE, body.to_string().into_bytes()),
        BodyEncoding::Proto => {
            let compiled = if query.append_key.is_none() || query.cursor_key.is_none() {
                compiled_resource_keys(&route, &resource_id)
            } else {
                None
            };
            let append_key = query
                .append_key
                .clone()
                .or_else(|| compiled.as_ref().map(|c| c.0.clone()))
                .unwrap_or_default();
            let cursor_key = query
                .cursor_key
                .clone()
                .or_else(|| compiled.as_ref().map(|c| c.1.clone()))
                .unwrap_or_default();
            let delta = aether_literal_json::resource_state_delta(
                &body,
                &resource_id,
                &append_key,
                &cursor_key,
            );
            match aether_literal_json::layout_response_bytes_with_delta(delta) {
                Ok(b) => (PROTOBUF_CONTENT_TYPE, b),
                Err(e) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        }
    };

    let etag = match &auth_seed_opt {
        Some(seed) => {
            let base = resource_etag(&bytes);
            let bare = base.trim_matches('"');
            format!("\"{bare}{}\"", seed.etag_salt_fragment())
        }
        None => resource_etag(&bytes),
    };
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(VARY, HeaderValue::from_static("Accept"));
    resp_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if let Some(ref seed) = auth_seed_opt {
        crate::auth::insert_auth_vary_headers(&mut resp_headers);
        crate::auth::apply_auth_cache_control(&mut resp_headers, seed, false);
    }
    if let Ok(v) = HeaderValue::from_str(&etag) {
        resp_headers.insert(ETAG, v);
    }
    if if_none_match_hits(&headers, &etag) {
        return (StatusCode::NOT_MODIFIED, resp_headers).into_response();
    }
    resp_headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    (StatusCode::OK, resp_headers, bytes).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mock_resource_list_finds_top_level_dotted_and_wrapped_lists() {
        let mock = json!({
            "feed": [1, 2],
            "nested": {"items": [3]},
            "a": {"b": [4]},
            "a.c": [5],
            "scalar": 1,
        });
        assert_eq!(mock_resource_list(&mock, "feed"), Some(&vec![json!(1), json!(2)]));
        assert_eq!(mock_resource_list(&mock, "nested"), Some(&vec![json!(3)]));
        assert_eq!(mock_resource_list(&mock, "a.b"), Some(&vec![json!(4)]));
        assert_eq!(mock_resource_list(&mock, "a.c"), Some(&vec![json!(5)]));
        assert_eq!(mock_resource_list(&mock, "scalar"), None);
        assert_eq!(mock_resource_list(&mock, "missing"), None);
    }

    #[test]
    fn page_body_pages_until_the_last_page_has_no_cursor() {
        let items: Vec<_> = (0..5).map(|i| json!(i)).collect();
        assert_eq!(page_body(&items, 0, 2), json!({"items": [0, 1], "nextCursor": "2"}));
        assert_eq!(page_body(&items, 2, 2), json!({"items": [2, 3], "nextCursor": "4"}));
        assert_eq!(page_body(&items, 4, 2), json!({"items": [4]}));
        assert_eq!(page_body(&items, 0, 5), json!({"items": [0, 1, 2, 3, 4]}));
        assert_eq!(page_body(&items, 9, 2), json!({"items": []}));
    }

    #[test]
    fn if_none_match_accepts_exact_weak_and_wildcard() {
        let etag = resource_etag(b"x");
        let with = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(IF_NONE_MATCH, HeaderValue::from_str(v).unwrap());
            h
        };
        assert!(if_none_match_hits(&with(&etag), &etag));
        assert!(if_none_match_hits(&with(&format!("W/{etag}")), &etag));
        assert!(if_none_match_hits(&with(&format!("\"other\", {etag}")), &etag));
        assert!(if_none_match_hits(&with("*"), &etag));
        assert!(!if_none_match_hits(&with("\"other\""), &etag));
        assert!(!if_none_match_hits(&HeaderMap::new(), &etag));
    }
}
