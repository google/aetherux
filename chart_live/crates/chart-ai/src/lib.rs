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

//! Bring-your-own-model AI for chart-live charts, shared by every host: selection-aware editing
//! with validation, repair and constraints ([`edit`]), talk-to-select without a model
//! ([`select`]), chart from image ([`image`]), voice session setup ([`voice`]), and the provider
//! wire formats ([`provider`]).
//!
//! The crate makes no network calls by itself except through a [`provider::Transport`] the
//! caller supplies; mobile hosts drive it through [`ffi_call`] with their own HTTP stack.

#![forbid(unsafe_code)]

pub mod edit;
pub mod image;
pub mod provider;
pub mod select;
pub mod voice;

use serde_json::{json, Value};

pub use edit::{Dialect, EditRequest, EditResult, Validation};
pub use provider::{ApiKind, CurlTransport, Message, MockTransport, Provider, Transport};
pub use select::{select, SelectMode, Selection};

fn provider_from_json(v: &Value) -> Result<Provider, String> {
    let kind = v.get("api").and_then(Value::as_str).and_then(ApiKind::parse).unwrap_or(ApiKind::OpenAi);
    Ok(Provider {
        kind,
        endpoint: v.get("endpoint").and_then(Value::as_str).ok_or("`provider.endpoint` is required")?.to_string(),
        model: v.get("model").and_then(Value::as_str).unwrap_or("").to_string(),
        api_key: v.get("apiKey").and_then(Value::as_str).map(str::to_string),
        temperature: v.get("temperature").and_then(Value::as_f64),
        max_tokens: v.get("maxTokens").and_then(Value::as_u64).unwrap_or(8192) as u32,
    })
}

fn messages_from_json(v: &Value) -> Vec<Message> {
    v.as_array().map(|a| a.iter().filter_map(Message::from_json).collect()).unwrap_or_default()
}

fn messages_json(m: &[Message]) -> Value {
    Value::Array(m.iter().map(Message::to_json).collect())
}

fn picks(v: &Value) -> Vec<Value> {
    v.get("picks").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// JSON-in, JSON-out entry point for FFI hosts (`d3_live_ai_call`, `mermaid_live_ai_call`).
///
/// `{"op": ..., ...}` with ops:
///
/// | op | input | output |
/// | :--- | :--- | :--- |
/// | `select` | `picks`, `query` | `Selection` |
/// | `select_messages` | `picks`, `query` | `{messages}` |
/// | `parse_select_reply` | `picks`, `reply` | `Selection` |
/// | `edit_messages` | an `EditRequest` | `{messages}` |
/// | `repair_message` | `dialect`, `diagnostics`, `violations` | `{message}` |
/// | `extract_code` | `reply`, `dialect` | `{code, data?}` |
/// | `check_constraints` | `constraints`, `before`, `after` (validations) | `{violations}` |
/// | `build_request` | `provider`, `messages` | `{url, method, headers, body}` |
/// | `parse_response` | `provider.api`, `body` | `{text}` |
/// | `voice_setup` | `protocol` (`gemini`/`realtime`), `model`, `title`, `selection`, `brush`, `voice` | setup message |
/// | `tool_action` | `name`, `args` | host action |
///
/// Errors come back as `{"error": message}`.
pub fn ffi_call(request: &str) -> String {
    let result = (|| -> Result<Value, String> {
        let v: Value = serde_json::from_str(request).map_err(|e| format!("invalid request JSON: {e}"))?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
        let dialect = Dialect::parse(s("dialect")).unwrap_or(Dialect::D3);
        Ok(match s("op") {
            "select" => select(&picks(&v), s("query")).to_json(),
            "select_messages" => json!({"messages": messages_json(&edit::select_messages(&picks(&v), s("query")))}),
            "parse_select_reply" => edit::parse_select_reply(s("reply"), &picks(&v)).to_json(),
            "edit_messages" => json!({"messages": messages_json(&edit::edit_messages(&EditRequest::from_json(&v)?))}),
            "repair_message" => {
                let diags = v.get("diagnostics").and_then(Value::as_array).cloned().unwrap_or_default();
                let viol: Vec<String> = v
                    .get("violations")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                json!({"message": edit::repair_message(dialect, &diags, &viol).to_json()})
            }
            "extract_code" => json!({"code": edit::extract_code(s("reply"), dialect), "data": edit::extract_json_block(s("reply"))}),
            "check_constraints" => {
                let c = edit::Constraints::from_json(v.get("constraints").unwrap_or(&Value::Null));
                let before = Validation::from_json(v.get("before").unwrap_or(&Value::Null));
                let after = Validation::from_json(v.get("after").unwrap_or(&Value::Null));
                json!({"violations": edit::check_constraints(&c, &before, &after)})
            }
            "build_request" => {
                let p = provider_from_json(v.get("provider").ok_or("`provider` is required")?)?;
                provider::build_request(&p, &messages_from_json(v.get("messages").unwrap_or(&Value::Null))).to_json()
            }
            "parse_response" => {
                let kind = v["provider"]["api"].as_str().and_then(ApiKind::parse).unwrap_or(ApiKind::OpenAi);
                json!({"text": provider::parse_response(kind, s("body"))?})
            }
            "voice_setup" => {
                let sel = v.get("selection").and_then(Value::as_array).cloned().unwrap_or_default();
                let ctx = voice::context_text(s("title"), &sel, v.get("brush").unwrap_or(&Value::Null));
                let voice_name = v.get("voice").and_then(Value::as_str);
                match s("protocol") {
                    "realtime" | "openai" => voice::realtime_session_update(s("model"), &ctx, voice_name),
                    _ => voice::gemini_live_setup(s("model"), &ctx, voice_name),
                }
            }
            "tool_action" => voice::tool_action(s("name"), v.get("args").unwrap_or(&Value::Null))?,
            other => return Err(format!("unknown op `{other}`")),
        })
    })();
    match result {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(v: Value) -> Value {
        serde_json::from_str(&ffi_call(&v.to_string())).unwrap()
    }

    #[test]
    fn ffi_ops_round_trip() {
        let picks = json!([{"id": "a", "label": "Alpha"}, {"id": "b", "label": "Beta"}]);
        assert_eq!(call(json!({"op": "select", "picks": picks, "query": "beta"}))["ids"], json!(["b"]));
        let m = call(json!({"op": "edit_messages", "code": "x();", "instruction": "y", "selection": [{"id": "a"}]}));
        assert_eq!(m["messages"][0]["role"], "system");
        let req = call(json!({"op": "build_request", "provider": {"api": "gemini", "endpoint": "https://g.test", "apiKey": "k"}, "messages": m["messages"]}));
        assert!(req["body"].as_str().unwrap().contains("systemInstruction"));
        assert_eq!(call(json!({"op": "parse_response", "provider": {"api": "anthropic"}, "body": "{\"content\":[{\"text\":\"hi\"}]}"}))["text"], "hi");
        assert_eq!(call(json!({"op": "extract_code", "reply": "```js\na();\n```"}))["code"], "a();\n");
        let v = call(json!({"op": "check_constraints", "constraints": {"preservePicks": ["a"]}, "before": {"ok": true}, "after": {"ok": true, "pickIds": ["b"]}}));
        assert_eq!(v["violations"].as_array().unwrap().len(), 1);
        assert_eq!(call(json!({"op": "voice_setup", "model": "m"}))["setup"]["model"], "models/m");
        assert_eq!(call(json!({"op": "tool_action", "name": "undo_edit"}))["action"], "undo");
        assert!(call(json!({"op": "nope"}))["error"].as_str().unwrap().contains("nope"));
        assert!(call(json!({"op": "parse_response", "body": "{}"}))["error"].is_string());
    }
}
