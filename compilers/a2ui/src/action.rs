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

//! Rebuilds an A2UI v1.0 client-to-server `action` message from the JSON
//! parameters posted by a compiled `SERVER_ACTION` to [`crate::ACTION_URL`].
//!
//! When [`crate::controls`] lowers an `action.event`, it stamps the routing
//! metadata into `__a2ui_*` keys (`__a2ui_route`, `__a2ui_surface`,
//! `__a2ui_event`, `__a2ui_source`, and optionally `__a2ui_user_message`,
//! `__a2ui_data_model`, and `__a2ui_catalog_ids`) alongside the event's
//! resolved `context` entries.
//! [`action_message`] reverses that packing into the canonical A2UI v1.0 wire
//! envelope without allocating intermediate `serde_json` trees.

use crate::catalog::is_basic_catalog_id;
use crate::controls::{
    PARAM_CALL_AGENT_FUNCTION, PARAM_CATALOG_IDS, PARAM_DATA_MODEL, PARAM_EVENT,
    PARAM_FUNCTION_CALL_ID, PARAM_FUNCTION_CATALOG_ID, PARAM_ROUTE, PARAM_SOURCE, PARAM_SURFACE,
    PARAM_USER_MESSAGE, PARAM_VERSION,
};
use crate::json::{write_json_string, Doc, Value};
use crate::model::{BASIC_CATALOG_ID, BASIC_CATALOG_ID_V0_9, PROTOCOL_VERSION};

/// A decoded A2UI v1.0 client-to-server action and its routing metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEnvelope {
    /// Canonical Aether route the surface is served at (e.g. `"/restaurants"`).
    pub route: String,
    /// Target A2UI `surfaceId`.
    pub surface_id: String,
    /// The `action.event.name` triggered by the user.
    pub event_name: String,
    /// The component id that dispatched the action.
    pub source_component_id: String,
    /// Serialized A2UI v1.0 `{"version":"v1.0","action":{...}}` JSON payload.
    pub json: String,
}

/// Normalizes any spelling of an A2UI route (`"restaurants"`, `"/restaurants/"`,
/// `"/restaurants.a2ui.json"`, `"/restaurants/index.a2ui.jsonl"`) to its
/// canonical `/path` form (`"/restaurants"` or `"/"`).
pub fn normalize_route(route: &str) -> String {
    let trimmed = route.trim().trim_matches('/');
    let stem = crate::strip_a2ui_extension(trimmed).trim_matches('/');
    if stem.is_empty() || stem == "index" {
        "/".to_string()
    } else if let Some(parent) = stem.strip_suffix("/index") {
        format!("/{parent}")
    } else {
        format!("/{stem}")
    }
}

/// Rebuilds an A2UI v1.0 `action` message from the JSON body of a
/// `SERVER_ACTION` request, stamping the current UTC wall-clock time.
pub fn action_message(params_json: &str) -> Result<ActionEnvelope, String> {
    action_message_with_catalogs(params_json, &[])
}

/// Rebuilds an A2UI v1.0 `action` message with explicit
/// `clientCapabilities.supportedCatalogIds`.
pub fn action_message_with_catalogs(
    params_json: &str,
    supported_catalog_ids: &[&str],
) -> Result<ActionEnvelope, String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    action_message_with_catalogs_at(params_json, secs, supported_catalog_ids)
}

/// Like [`action_message`], but stamps `unix_secs` as the RFC 3339 UTC
/// `timestamp` (for deterministic tests and replay). Accepts either a JSON
/// object body (`application/json`) or a URL-encoded form body
/// (`application/x-www-form-urlencoded`).
pub fn action_message_at(params_json: &str, unix_secs: u64) -> Result<ActionEnvelope, String> {
    action_message_with_catalogs_at(params_json, unix_secs, &[])
}

/// Like [`action_message_at`], but also stamps
/// `clientCapabilities.supportedCatalogIds` when `supported_catalog_ids` (or
/// `__a2ui_catalog_ids` in `params_json`) is non-empty.
pub fn action_message_with_catalogs_at(
    params_json: &str,
    unix_secs: u64,
    supported_catalog_ids: &[&str],
) -> Result<ActionEnvelope, String> {
    let trimmed = params_json.trim();
    let converted;
    let json_input =
        if !trimmed.starts_with('{') && !trimmed.starts_with('[') && trimmed.contains('=') {
            converted = form_urlencoded_to_json(trimmed)?;
            converted.as_str()
        } else {
            params_json
        };
    let doc =
        Doc::parse(json_input).map_err(|e| format!("invalid action params JSON: {}", e.message))?;
    if doc.root_count() != 1 {
        return Err("expected a single JSON object of action params".to_string());
    }
    let root = doc
        .roots()
        .next()
        .filter(Value::is_object)
        .ok_or_else(|| "expected a JSON object of action params".to_string())?;

    let raw_route = root
        .get(PARAM_ROUTE)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing or empty {PARAM_ROUTE}"))?;
    let route = normalize_route(raw_route);

    let agent_fn = root
        .get(PARAM_CALL_AGENT_FUNCTION)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let event_name = if let Some(fn_name) = agent_fn {
        fn_name.to_string()
    } else {
        root.get(PARAM_EVENT)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("missing or empty {PARAM_EVENT}"))?
            .to_string()
    };

    let surface_id = root.get(PARAM_SURFACE).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let source_component_id =
        root.get(PARAM_SOURCE).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let user_message = root.get(PARAM_USER_MESSAGE).and_then(|v| v.as_str());
    let data_model = root.get(PARAM_DATA_MODEL);
    let version = root
        .get(PARAM_VERSION)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| crate::model::is_supported_version(v))
        .unwrap_or(PROTOCOL_VERSION);

    let mut catalog_ids: Vec<String> = Vec::new();
    let mut add_catalog_id = |id: &str| {
        let id = id.trim();
        if !id.is_empty() && !catalog_ids.iter().any(|c| c == id) {
            catalog_ids.push(id.to_string());
        }
    };
    for id in supported_catalog_ids {
        add_catalog_id(id);
    }
    if let Some(param_cats) = root.get(PARAM_CATALOG_IDS) {
        if param_cats.is_array() {
            for el in param_cats.elements() {
                if let Some(s) = el.as_str() {
                    add_catalog_id(s);
                }
            }
        } else if let Some(s) = param_cats.as_str() {
            // Native clients stringify every param: accept a JSON array string
            // as well as a comma-separated list.
            let trimmed = s.trim();
            let parsed = trimmed.starts_with('[').then(|| Doc::parse(trimmed).ok()).flatten();
            match parsed.as_ref().and_then(|d| d.roots().next()).filter(|v| v.is_array()) {
                Some(arr) => {
                    for el in arr.elements() {
                        if let Some(s) = el.as_str() {
                            add_catalog_id(s);
                        }
                    }
                }
                None => {
                    for item in trimmed.split(',') {
                        add_catalog_id(item);
                    }
                }
            }
        }
    }
    // The client always renders the basic catalog; advertise it alongside any
    // custom catalog so the agent does not assume it is unsupported.
    if !catalog_ids.is_empty() && !catalog_ids.iter().any(|c| is_basic_catalog_id(c)) {
        let basic_id = if crate::model::is_v09_version(version) {
            BASIC_CATALOG_ID_V0_9
        } else {
            BASIC_CATALOG_ID
        };
        catalog_ids.insert(0, basic_id.to_string());
    }

    // Collect context keys in source order, deduplicating repeated keys with
    // last-wins semantics to match `Value::get`.
    let mut context_entries: Vec<(&str, Value<'_>)> = Vec::with_capacity(root.len());
    for (k, v) in root.members() {
        if k.starts_with("__a2ui_") {
            continue;
        }
        if let Some(existing) = context_entries.iter_mut().find(|(ek, _)| *ek == k) {
            existing.1 = v;
        } else {
            context_entries.push((k, v));
        }
    }

    if let Some(fn_name) = agent_fn {
        let fn_call_id = root
            .get(PARAM_FUNCTION_CALL_ID)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{surface_id}-{source_component_id}-{fn_name}"));
        let fn_cat_id = root
            .get(PARAM_FUNCTION_CATALOG_ID)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let call_key = if crate::model::is_v09_version(version) { "call" } else { "@call" };
        let mut out = String::with_capacity(params_json.len() + 160);
        out.push_str("{\"version\":\"");
        out.push_str(version);
        out.push_str("\",\"callAgentFunction\":{\"surfaceId\":");
        write_json_string(&mut out, &surface_id);
        out.push_str(",\"functionCallId\":");
        write_json_string(&mut out, &fn_call_id);
        out.push_str(",\"callFunction\":{\"");
        out.push_str(call_key);
        out.push_str("\":");
        write_json_string(&mut out, fn_name);
        if let Some(fc) = fn_cat_id {
            out.push_str(",\"catalogId\":");
            write_json_string(&mut out, fc);
        }
        if !context_entries.is_empty() {
            out.push_str(",\"args\":{");
            for (i, (k, v)) in context_entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_string(&mut out, k);
                out.push(':');
                write_decoded_param(&mut out, *v);
            }
            out.push('}');
        }
        out.push_str("}}");
        if !catalog_ids.is_empty() {
            out.push_str(",\"clientCapabilities\":{\"supportedCatalogIds\":[");
            for (i, cid) in catalog_ids.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_string(&mut out, cid);
            }
            out.push_str("]}");
        }
        out.push('}');
        return Ok(ActionEnvelope {
            route,
            surface_id,
            event_name,
            source_component_id,
            json: out,
        });
    }

    let timestamp = rfc3339_utc(unix_secs);
    let mut out = String::with_capacity(params_json.len() + 160);
    out.push_str("{\"version\":\"");
    out.push_str(version);
    out.push_str("\",\"action\":{\"name\":");
    write_json_string(&mut out, &event_name);
    out.push_str(",\"surfaceId\":");
    write_json_string(&mut out, &surface_id);
    out.push_str(",\"sourceComponentId\":");
    write_json_string(&mut out, &source_component_id);
    out.push_str(",\"timestamp\":");
    write_json_string(&mut out, &timestamp);
    if let Some(msg) = user_message {
        out.push_str(",\"userMessage\":");
        write_json_string(&mut out, msg);
    }
    out.push_str(",\"context\":{");
    for (i, (k, v)) in context_entries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_json_string(&mut out, k);
        out.push(':');
        write_decoded_param(&mut out, *v);
    }
    out.push('}');
    if let Some(model) = data_model {
        out.push_str(",\"metadata\":{\"extensions\":{\"aether_data_model\":");
        write_decoded_param(&mut out, model);
        out.push_str("}}");
    }
    out.push('}');
    if !catalog_ids.is_empty() {
        out.push_str(",\"clientCapabilities\":{\"supportedCatalogIds\":[");
        for (i, cid) in catalog_ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_json_string(&mut out, cid);
        }
        out.push_str("]}");
    }
    out.push('}');

    Ok(ActionEnvelope { route, surface_id, event_name, source_component_id, json: out })
}

/// Native clients send every `ServerActionParams` entry as a string; when a
/// context value was bound to a nested object or array, its stringified JSON
/// is decoded back into structured JSON so the agent receives the original
/// shape.
fn write_decoded_param(out: &mut String, v: Value<'_>) {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        let looks_structured = (trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']'));
        if looks_structured {
            if let Ok(inner) = Doc::parse(trimmed) {
                if inner.root_count() == 1 {
                    if let Some(root) = inner.roots().next() {
                        if root.is_object() || root.is_array() {
                            root.write_json(out);
                            return;
                        }
                    }
                }
            }
        }
    }
    v.write_json(out);
}

/// Formats `secs` (seconds since Unix epoch) as `YYYY-MM-DDTHH:MM:SSZ` using
/// Howard Hinnant's civil-from-days algorithm.
pub fn rfc3339_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Converts an `application/x-www-form-urlencoded` body (`k=v&k2=v2`) into a
/// JSON object string so no-JS form posts and JSON action posts share the same
/// decoder.
fn form_urlencoded_to_json(form: &str) -> Result<String, String> {
    let mut out = String::with_capacity(form.len() + 32);
    out.push('{');
    let mut first = true;
    for pair in form.split('&').filter(|p| !p.is_empty()) {
        let Some((raw_k, raw_v)) = pair.split_once('=') else {
            return Err("invalid form-urlencoded pair without '='".to_string());
        };
        let k = percent_decode(raw_k)?;
        let v = percent_decode(raw_v)?;
        if !first {
            out.push(',');
        }
        first = false;
        write_json_string(&mut out, &k);
        out.push(':');
        write_json_string(&mut out, &v);
    }
    out.push('}');
    Ok(out)
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char)
                    .to_digit(16)
                    .ok_or_else(|| "invalid percent escape in form body".to_string())?;
                let lo = (bytes[i + 2] as char)
                    .to_digit(16)
                    .ok_or_else(|| "invalid percent escape in form body".to_string())?;
                out.push(((hi << 4) | lo) as u8);
                i += 3;
            }
            b'%' => return Err("truncated percent escape in form body".to_string()),
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "form-urlencoded value is not valid UTF-8".to_string())
}

/// Converts compiler diagnostics in `sink` into spec-compliant A2UI client-to-server
/// `error` message JSON strings (`renderer_to_agent.json` in v1.0, `client_to_server.json`
/// in v0.9).
pub fn error_messages(
    surface_id: &str,
    version: &str,
    sink: &aether_common::DiagnosticSink,
) -> Vec<String> {
    let ver = if crate::model::is_supported_version(version) { version } else { PROTOCOL_VERSION };
    let mut out = Vec::with_capacity(sink.diagnostics.len());
    for d in &sink.diagnostics {
        if d.code == "A2UI1021" {
            // `UnwiredAction` is a developer hint for static compilation, not a runtime protocol
            // error to report back to the agent.
            continue;
        }
        let code = match d.code.as_str() {
            "A2UI1022" => "UNALLOWED_PARENT",
            "A2UI1023" => "UNALLOWED_CHILD",
            "A2UI1004" | "A2UI1006" | "A2UI1009" | "A2UI1010" | "A2UI1011" | "A2UI1012"
            | "A2UI1014" | "A2UI1017" | "A2UI1018" | "A2UI1019" => "VALIDATION_FAILED",
            other => other,
        };
        let path = match &d.node_id {
            Some(nid) if !nid.is_empty() => format!("/components/{nid}"),
            _ => "/".to_string(),
        };
        let text = if d.explanation.is_empty() { &d.message } else { &d.explanation };
        let mut msg = String::with_capacity(128 + text.len());
        msg.push_str("{\"version\":");
        write_json_string(&mut msg, ver);
        msg.push_str(",\"error\":{\"code\":");
        write_json_string(&mut msg, code);
        msg.push_str(",\"surfaceId\":");
        write_json_string(&mut msg, surface_id);
        if matches!(code, "VALIDATION_FAILED" | "UNALLOWED_PARENT" | "UNALLOWED_CHILD") {
            msg.push_str(",\"path\":");
            write_json_string(&mut msg, &path);
        }
        msg.push_str(",\"message\":");
        write_json_string(&mut msg, text);
        msg.push_str("}}");
        out.push(msg);
    }
    out
}

/// Builds a spec-compliant A2UI v1.0 client-to-server `error` envelope tied to a
/// `functionCallId` (which per `renderer_to_agent.json` is mutually exclusive with
/// `surfaceId`).
pub fn function_error_message(
    function_call_id: &str,
    version: &str,
    code: &str,
    message: &str,
) -> String {
    let ver = if crate::model::is_supported_version(version) { version } else { PROTOCOL_VERSION };
    let normalized_code = match code.trim() {
        "" | "VALIDATION_FAILED" | "UNALLOWED_PARENT" | "UNALLOWED_CHILD" => "FUNCTION_FAILED",
        other => other,
    };
    let mut out =
        String::with_capacity(96 + function_call_id.len() + normalized_code.len() + message.len());
    out.push_str("{\"version\":");
    write_json_string(&mut out, ver);
    out.push_str(",\"error\":{\"code\":");
    write_json_string(&mut out, normalized_code);
    out.push_str(",\"functionCallId\":");
    write_json_string(&mut out, function_call_id);
    out.push_str(",\"message\":");
    write_json_string(&mut out, message);
    out.push_str("}}");
    out
}

/// Builds a spec-compliant `a2uiRendererCapabilities` (v1.0 `renderer_capabilities.json`)
/// or `a2uiClientCapabilities` (v0.9 `client_capabilities.json`) JSON payload for A2A
/// transport metadata.
pub fn capabilities_message(
    version: &str,
    supported_catalog_ids: &[&str],
    inline_catalogs: &[&crate::catalog::CatalogSchema],
) -> String {
    let is_v09 = crate::model::is_v09_version(version);
    let top_key = if is_v09 { "v0.9" } else { "v1.0" };
    let basic_id = if is_v09 { BASIC_CATALOG_ID_V0_9 } else { BASIC_CATALOG_ID };
    let mut ids: Vec<&str> =
        Vec::with_capacity(supported_catalog_ids.len() + inline_catalogs.len() + 1);
    ids.push(basic_id);
    for id in supported_catalog_ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !ids.iter().any(|existing| *existing == trimmed) {
            ids.push(trimmed);
        }
    }
    for cat in inline_catalogs {
        let trimmed = cat.catalog_id.trim();
        if !trimmed.is_empty() && !ids.iter().any(|existing| *existing == trimmed) {
            ids.push(trimmed);
        }
    }
    let mut out = String::with_capacity(256 + inline_catalogs.len() * 512);
    out.push_str("{\"");
    out.push_str(top_key);
    out.push_str("\":{\"supportedCatalogIds\":[");
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_json_string(&mut out, id);
    }
    out.push(']');
    if !inline_catalogs.is_empty() {
        out.push_str(",\"inlineCatalogs\":[");
        for (i, cat) in inline_catalogs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            if is_v09 {
                out.push_str("{\"catalogId\":");
                write_json_string(&mut out, &cat.catalog_id);
                out.push_str(",\"components\":{");
                for (ci, (cname, _)) in cat.components.iter().enumerate() {
                    if ci > 0 {
                        out.push(',');
                    }
                    write_json_string(&mut out, cname);
                    out.push_str(":{\"type\":\"object\"}");
                }
                out.push('}');
                if !cat.functions.is_empty() {
                    out.push_str(",\"functions\":[");
                    for (fi, (fname, fspec)) in cat.functions.iter().enumerate() {
                        if fi > 0 {
                            out.push(',');
                        }
                        out.push_str("{\"name\":");
                        write_json_string(&mut out, fname);
                        if !fspec.description.is_empty() {
                            out.push_str(",\"description\":");
                            write_json_string(&mut out, &fspec.description);
                        }
                        out.push_str(",\"parameters\":{\"type\":\"object\"},\"returnType\":");
                        write_json_string(&mut out, &fspec.return_type);
                        out.push('}');
                    }
                    out.push(']');
                }
                out.push('}');
            } else {
                out.push_str(cat.to_json().trim());
            }
        }
        out.push(']');
    }
    out.push_str("}}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_normalize_across_spellings() {
        assert_eq!(normalize_route("restaurants"), "/restaurants");
        assert_eq!(normalize_route("/restaurants/"), "/restaurants");
        assert_eq!(normalize_route("/a/b.a2ui.json"), "/a/b");
        assert_eq!(normalize_route("/a/b.a2ui.jsonl"), "/a/b");
        assert_eq!(normalize_route("index.a2ui.json"), "/");
        assert_eq!(normalize_route("/restaurants/index.a2ui.json"), "/restaurants");
        assert_eq!(normalize_route("/"), "/");
    }

    #[test]
    fn action_params_become_a_v1_action_with_decoded_context_and_data_model() {
        let params = r#"{
            "__a2ui_route": "restaurants",
            "__a2ui_surface": "restaurant-list",
            "__a2ui_event": "book_restaurant",
            "__a2ui_source": "template-book-button",
            "__a2ui_user_message": "Book a table at RedFarm",
            "__a2ui_data_model": "{\"partySize\":4}",
            "restaurantName": "RedFarm",
            "party": 4,
            "contact": "{\"email\":\"a@b.c\"}",
            "tags": "[\"dim-sum\",\"west-village\"]",
            "notJson": "{unclosed"
        }"#;
        let env = action_message_at(params, 1_700_000_000).unwrap();
        assert_eq!(env.route, "/restaurants");
        assert_eq!(env.surface_id, "restaurant-list");
        assert_eq!(env.event_name, "book_restaurant");
        assert_eq!(env.source_component_id, "template-book-button");

        let parsed = Doc::parse(&env.json).unwrap();
        let root = parsed.roots().next().unwrap();
        assert_eq!(root.get("version").and_then(|v| v.as_str()), Some("v1.0"));
        let action = root.get("action").unwrap();
        assert_eq!(action.get("name").and_then(|v| v.as_str()), Some("book_restaurant"));
        assert_eq!(action.get("surfaceId").and_then(|v| v.as_str()), Some("restaurant-list"));
        assert_eq!(
            action.get("sourceComponentId").and_then(|v| v.as_str()),
            Some("template-book-button")
        );
        assert_eq!(action.get("timestamp").and_then(|v| v.as_str()), Some("2023-11-14T22:13:20Z"));
        assert_eq!(
            action.get("userMessage").and_then(|v| v.as_str()),
            Some("Book a table at RedFarm")
        );
        let ctx = action.get("context").unwrap();
        assert!(ctx.get("__a2ui_route").is_none());
        assert_eq!(ctx.get("restaurantName").and_then(|v| v.as_str()), Some("RedFarm"));
        assert_eq!(ctx.get("party").and_then(|v| v.as_i64()), Some(4));
        assert_eq!(
            ctx.get("contact").and_then(|c| c.get("email")).and_then(|v| v.as_str()),
            Some("a@b.c")
        );
        assert_eq!(ctx.get("tags").unwrap().len(), 2);
        assert_eq!(ctx.get("notJson").and_then(|v| v.as_str()), Some("{unclosed"));

        let dm = action
            .get("metadata")
            .and_then(|m| m.get("extensions"))
            .and_then(|e| e.get("aether_data_model"))
            .unwrap();
        assert_eq!(dm.get("partySize").and_then(|v| v.as_i64()), Some(4));
    }

    #[test]
    fn duplicate_context_keys_keep_last_value_and_concatenated_json_stays_string() {
        let params = r#"{
            "__a2ui_route": "/r",
            "__a2ui_event": "go",
            "k": "first",
            "k": "second",
            "twoRoots": "{\"a\":1} {\"b\":2}"
        }"#;
        let env = action_message_at(params, 0).unwrap();
        let parsed = Doc::parse(&env.json).unwrap();
        let ctx = parsed.roots().next().unwrap().get("action").unwrap().get("context").unwrap();
        assert_eq!(ctx.len(), 2);
        assert_eq!(ctx.get("k").and_then(|v| v.as_str()), Some("second"));
        assert_eq!(ctx.get("twoRoots").and_then(|v| v.as_str()), Some("{\"a\":1} {\"b\":2}"));
    }

    #[test]
    fn missing_required_params_or_non_object_inputs_fail_cleanly() {
        assert!(action_message("not json").is_err());
        assert!(action_message("[]").is_err());
        assert!(action_message("{} {}").is_err());
        assert!(action_message(r#"{"__a2ui_event":"e"}"#).is_err());
        assert!(action_message(r#"{"__a2ui_route":"/r"}"#).is_err());
        assert!(action_message(r#"{"__a2ui_route":"   ","__a2ui_event":"e"}"#).is_err());
        assert!(action_message(r#"{"__a2ui_route":"/r","__a2ui_event":""}"#).is_err());
    }

    #[test]
    fn timestamps_format_civil_dates() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(rfc3339_utc(1_709_210_096), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn form_urlencoded_action_bodies_decode() {
        let form = "__a2ui_route=%2Frestaurants&__a2ui_event=go&name=Han+Dynasty&meta=%7B%22vip%22%3Atrue%7D";
        let env = action_message_at(form, 0).unwrap();
        assert_eq!(env.route, "/restaurants");
        assert_eq!(env.event_name, "go");
        let parsed = Doc::parse(&env.json).unwrap();
        let ctx = parsed.roots().next().unwrap().get("action").unwrap().get("context").unwrap();
        assert_eq!(ctx.get("name").and_then(|v| v.as_str()), Some("Han Dynasty"));
        assert_eq!(
            ctx.get("meta").and_then(|m| m.get("vip")).and_then(|v| v.as_bool()),
            Some(true)
        );
    }
}
