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

//! The one JSON <-> `LiteralValue` encoding shared by every producer and
//! consumer of Aether state: the compilers (screen `initial_state`, static
//! `SET_STATE` values), the dev server and host resolver (`LayoutResponse`
//! `state_delta`, resource responses), and the client core.
//!
//! Structured JSON (arrays, objects) is always encoded as native
//! `LiteralList` / `LiteralStruct` messages, never as JSON text inside a
//! `string_value`. A JSON string is always a `string_value`, even when its text
//! happens to look like JSON (`"[1]"` stays a string).

use layout_rust_proto as proto;
use protobuf::{Parse as _, Serialize as _};

/// Types one JSON value as a `LiteralValue`: booleans and integers as
/// themselves, other numbers as doubles, strings as strings, `null` as an
/// unset `LiteralValue` (no value field set, which [`literal_value_to_json`]
/// reads back as `null`), and arrays and objects as native `LiteralList` /
/// `LiteralStruct` messages (recursively).
pub fn json_to_literal_value(value: &serde_json::Value) -> proto::LiteralValue {
    let mut literal = proto::LiteralValue::new();
    match value {
        serde_json::Value::Null => {}
        serde_json::Value::Bool(b) => literal.set_bool_value(*b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => literal.set_int_value(i),
            None => literal.set_double_value(n.as_f64().unwrap_or(f64::NAN)),
        },
        serde_json::Value::String(s) => literal.set_string_value(s.as_str()),
        serde_json::Value::Array(items) => {
            let mut list = proto::LiteralList::new();
            {
                let mut list_items = list.items_mut();
                for item in items {
                    list_items.push(json_to_literal_value(item));
                }
            }
            literal.set_list_value(list);
        }
        serde_json::Value::Object(map) => {
            let mut st = proto::LiteralStruct::new();
            {
                let mut fields = st.fields_mut();
                for (k, v) in map {
                    fields.insert(k.as_str(), json_to_literal_value(v));
                }
            }
            literal.set_struct_value(st);
        }
    }
    literal
}

/// The inverse of [`json_to_literal_value`]: a `LiteralValue` as JSON. Struct
/// keys are emitted sorted, so the output is deterministic. An unset value (and
/// a non-finite double) is `null`.
pub fn literal_value_to_json(v: &proto::LiteralValueView<'_>) -> serde_json::Value {
    if v.has_list_value() {
        serde_json::Value::Array(
            v.list_value().items().iter().map(|item| literal_value_to_json(&item)).collect(),
        )
    } else if v.has_struct_value() {
        let mut entries: Vec<(String, serde_json::Value)> = v
            .struct_value()
            .fields()
            .into_iter()
            .filter_map(|(k, val)| {
                k.to_str().ok().map(|s| (s.to_string(), literal_value_to_json(&val)))
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        serde_json::Value::Object(entries.into_iter().collect())
    } else if v.has_string_value() {
        serde_json::Value::String(v.string_value().to_str().unwrap_or("").to_string())
    } else if v.has_int_value() {
        serde_json::Value::Number(serde_json::Number::from(v.int_value()))
    } else if v.has_double_value() {
        serde_json::Number::from_f64(v.double_value())
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if v.has_bool_value() {
        serde_json::Value::Bool(v.bool_value())
    } else {
        serde_json::Value::Null
    }
}

/// A `StateDelta` that `REPLACE`s each `(key, value)` of a JSON object at
/// `state_path = key`, with typed values. Non-object input yields an empty
/// delta. Keys are emitted in sorted order so the bytes are deterministic.
pub fn json_object_to_replace_delta(
    object: &serde_json::Map<String, serde_json::Value>,
) -> proto::StateDelta {
    let mut delta = proto::StateDelta::new();
    {
        let mut ops = delta.operations_mut();
        let mut keys: Vec<&String> = object.keys().collect();
        keys.sort();
        for key in keys {
            ops.push(replace_op(key, &object[key]));
        }
    }
    delta
}

/// One `REPLACE` operation writing `value` at `state_path`.
pub fn replace_op(state_path: &str, value: &serde_json::Value) -> proto::StatePatchOperation {
    let mut op = proto::StatePatchOperation::new();
    op.set_op(proto::PatchOpType::PatchOpReplace);
    op.set_state_path(state_path);
    op.set_value(json_to_literal_value(value));
    op
}

/// One `ADD` operation appending `value` at `state_path`. A list `value` is
/// spread into the target list by every client (see
/// `conformance/STATE_SEMANTICS.md`).
pub fn add_op(state_path: &str, value: &serde_json::Value) -> proto::StatePatchOperation {
    let mut op = proto::StatePatchOperation::new();
    op.set_op(proto::PatchOpType::PatchOpAdd);
    op.set_state_path(state_path);
    op.set_value(json_to_literal_value(value));
    op
}

/// JavaScript truthiness of a JSON value, as the core's resource JSON path
/// (`apply_resource_json`) and the web runtime (`applyResourceData`) test it:
/// `null`, `false`, `0`, `NaN` and `""` are falsy; arrays and objects (even
/// empty ones) are truthy.
fn json_truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

/// The `StateDelta` a protobuf client applies for one JSON resource page
/// `body` of the resource `ResourceSpec {id, append_key, cursor_key}`: the
/// exact inverse of the core's JSON resource path (`apply_resource_json`), so
/// a protobuf response produces the same state as the JSON body would
/// (`conformance/STATE_SEMANTICS.md` §3).
///
/// 1. `append_key` set: one `ADD` at `append_key` of the page, which is `body`
///    when it is an array, else the first *truthy* of `body[append_key]`,
///    `body.items`, `body.data`, `body.results`. No page (none present or
///    truthy, or a scalar body) emits no op, as the JSON path writes nothing.
/// 2. Otherwise one `REPLACE` at `id` with the whole body (object or array).
///    An empty `id` emits nothing (the JSON path's write gate rejects it).
/// 3. `cursor_key` set and `body` an object: one `REPLACE` at `cursor_key` of
///    the first truthy of `body.nextCursor`, `body.cursor`, else
///    `body[cursor_key]` whenever present (including `null`).
pub fn resource_state_delta(
    body: &serde_json::Value,
    id: &str,
    append_key: &str,
    cursor_key: &str,
) -> proto::StateDelta {
    let mut delta = proto::StateDelta::new();
    {
        let mut ops = delta.operations_mut();
        if !append_key.is_empty() {
            let page = match body {
                serde_json::Value::Array(_) => Some(body),
                serde_json::Value::Object(map) => [append_key, "items", "data", "results"]
                    .into_iter()
                    .filter_map(|k| map.get(k))
                    .find(|v| json_truthy(v)),
                _ => None,
            };
            if let Some(page) = page {
                ops.push(add_op(append_key, page));
            }
        } else if !id.is_empty() {
            ops.push(replace_op(id, body));
        }
        if !cursor_key.is_empty() {
            if let serde_json::Value::Object(map) = body {
                let next = map
                    .get("nextCursor")
                    .filter(|v| json_truthy(v))
                    .or_else(|| map.get("cursor").filter(|v| json_truthy(v)))
                    .or_else(|| map.get(cursor_key));
                if let Some(next) = next {
                    ops.push(replace_op(cursor_key, next));
                }
            }
        }
    }
    delta
}

/// A serialized `LayoutResponse` carrying only `delta` as its `state_delta`:
/// the protobuf body of a resource or server-action response. The
/// `state_delta` field is always present, even when `delta` has no
/// operations, so the client can tell it from a malformed body.
pub fn layout_response_bytes_with_delta(delta: proto::StateDelta) -> Result<Vec<u8>, String> {
    let mut response = proto::LayoutResponse::new();
    response.set_state_delta(delta);
    response.serialize().map(|b| b.to_vec()).map_err(|e| format!("serialize LayoutResponse: {e:?}"))
}

/// The state-key prefix of an experiment flag: `useExperiment("x")` (JSX) and
/// `rememberExperiment("x")` (Kotlin) read `sys.experiments.x` on every client.
pub const EXPERIMENT_FLAG_PREFIX: &str = "sys.experiments.";

/// The state key experiment flag `flag` is delivered and read under.
pub fn experiment_flag_key(flag: &str) -> String {
    format!("{EXPERIMENT_FLAG_PREFIX}{flag}")
}

/// Top-level `dynamic_state` keys that are not route state: dev-mode compiler
/// findings (`diagnostics`, shown by the web dev overlay) and the web SSR
/// environment (`sys`: theme / scale / platform taken from the request's
/// hints). Native clients derive `sys.*` from the device themselves, and the
/// core reserves `sys.*` / `_aether*` as renderer bookkeeping. Experiment flags
/// (`sys.experiments.<flag>`, [`EXPERIMENT_FLAG_PREFIX`]) are the exception:
/// no device knows them, so they are route state.
pub fn is_layout_state_key(key: &str) -> bool {
    if key.starts_with(EXPERIMENT_FLAG_PREFIX) && key.len() > EXPERIMENT_FLAG_PREFIX.len() {
        return true;
    }
    !(key.is_empty()
        || key == "diagnostics"
        || key == "sys"
        || key.starts_with("sys.")
        || key.starts_with("_aether"))
}

fn dynamic_state_object(
    json_bytes: &[u8],
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    if json_bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(serde_json::Map::new());
    }
    match serde_json::from_slice::<serde_json::Value>(json_bytes) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        Ok(serde_json::Value::Null) => Ok(serde_json::Map::new()),
        Ok(_) => Err("dynamic_state is not a JSON object".to_string()),
        Err(e) => Err(format!("dynamic_state is not valid JSON: {e}")),
    }
}

/// A `LayoutResponse.dynamic_state` JSON object (the route's merged state:
/// initial state, mock data, experiment flags) as a `StateDelta` of typed
/// `REPLACE` operations, one per key in sorted order, skipping the non-state
/// keys of [`is_layout_state_key`]. Empty input (or `null`) yields an empty
/// delta; any other non-object is an error.
pub fn dynamic_state_to_replace_delta(json_bytes: &[u8]) -> Result<proto::StateDelta, String> {
    layout_state_delta(json_bytes, &[])
}

/// The `state_delta` for a protobuf `LayoutResponse`:
/// [`dynamic_state_to_replace_delta`] of `dynamic_state_json`, minus every key
/// the screen in `visual_tree` (a serialized `UIScreen`) already carries in
/// `initial_state` with an equal value, since the client ingests that too. An
/// empty or undecodable `visual_tree` filters nothing.
pub fn layout_state_delta(
    dynamic_state_json: &[u8],
    visual_tree: &[u8],
) -> Result<proto::StateDelta, String> {
    let map = dynamic_state_object(dynamic_state_json)?;
    let screen = if visual_tree.is_empty() { None } else { proto::UIScreen::parse(visual_tree).ok() };
    let mut keys: Vec<&String> = map.keys().filter(|k| is_layout_state_key(k)).collect();
    keys.sort();
    let mut delta = proto::StateDelta::new();
    {
        let mut ops = delta.operations_mut();
        for key in keys {
            let value = &map[key];
            let in_screen = screen.as_ref().is_some_and(|s| {
                s.initial_state()
                    .get(key.as_str())
                    .is_some_and(|lit| literal_value_to_json(&lit) == *value)
            });
            if !in_screen {
                ops.push(replace_op(key, value));
            }
        }
    }
    Ok(delta)
}

/// Sets `response.state_delta` from its own `dynamic_state` and
/// `visual_tree` ([`layout_state_delta`]), for a response about to be sent to
/// a protobuf (native) client. Operations are appended after any the response
/// already carries; nothing is set when there is nothing to send. Returns the
/// number of operations added. `dynamic_state` itself is left untouched.
pub fn attach_layout_state_delta(response: &mut proto::LayoutResponse) -> Result<usize, String> {
    let delta = layout_state_delta(response.dynamic_state(), response.visual_tree())?;
    Ok(merge_into_state_delta(response, delta))
}

/// Appends `delta`'s operations to `response.state_delta` (setting it when
/// absent). Returns the number of operations appended; an empty `delta`
/// leaves the response unchanged.
pub fn merge_into_state_delta(
    response: &mut proto::LayoutResponse,
    delta: proto::StateDelta,
) -> usize {
    let added = delta.operations().len();
    if added == 0 {
        return 0;
    }
    if !response.has_state_delta() {
        response.set_state_delta(delta);
        return added;
    }
    let mut merged = response.state_delta().to_owned();
    {
        let mut ops = merged.operations_mut();
        for op in delta.operations() {
            ops.push(op.to_owned());
        }
    }
    response.set_state_delta(merged);
    added
}

/// Converts a shared [`aether_common::I18nMessage`] AST into a protobuf
/// [`proto::I18nMessage`].
pub fn i18n_message_to_proto(msg: &aether_common::I18nMessage) -> proto::I18nMessage {
    let mut out = proto::I18nMessage::new();
    {
        let mut tokens = out.tokens_mut();
        for tok in &msg.tokens {
            let mut ptok = proto::I18nToken::new();
            match tok {
                aether_common::I18nToken::Literal(s) => {
                    ptok.set_literal(s.as_str());
                }
                aether_common::I18nToken::Arg(name) => {
                    ptok.set_arg(name.as_str());
                }
                aether_common::I18nToken::FormattedArg(f) => {
                    let mut pf = proto::I18nFormattedArg::new();
                    pf.set_name(f.name.as_str());
                    pf.set_kind(f.kind.as_str());
                    pf.set_preset(f.preset.as_str());
                    ptok.set_formatted_arg(pf);
                }
                aether_common::I18nToken::Plural(p) => {
                    let mut pp = proto::I18nPlural::new();
                    pp.set_name(p.name.as_str());
                    pp.set_kind(p.kind.as_str());
                    pp.set_offset(p.offset);
                    {
                        let mut branches = pp.branches_mut();
                        for (k, branch_msg) in &p.branches {
                            branches.insert(k.as_str(), i18n_message_to_proto(branch_msg));
                        }
                    }
                    ptok.set_plural(pp);
                }
                aether_common::I18nToken::Pound(b) => {
                    ptok.set_pound(*b);
                }
                aether_common::I18nToken::Tag(t) => {
                    let mut pt = proto::I18nTag::new();
                    pt.set_name(t.name.as_str());
                    pt.set_children(i18n_message_to_proto(&t.children));
                    ptok.set_tag(pt);
                }
            }
            tokens.push(ptok);
        }
    }
    out
}

/// Converts a protobuf [`proto::I18nMessageView`] into a shared
/// [`aether_common::I18nMessage`] AST.
pub fn proto_to_i18n_message(view: &proto::I18nMessageView<'_>) -> aether_common::I18nMessage {
    let mut tokens = Vec::with_capacity(view.tokens().len());
    for ptok in view.tokens() {
        if ptok.has_literal() {
            tokens.push(aether_common::I18nToken::Literal(
                ptok.literal().to_str().unwrap_or("").to_string(),
            ));
        } else if ptok.has_arg() {
            tokens.push(aether_common::I18nToken::Arg(
                ptok.arg().to_str().unwrap_or("").to_string(),
            ));
        } else if ptok.has_formatted_arg() {
            let pf = ptok.formatted_arg();
            tokens.push(aether_common::I18nToken::FormattedArg(
                aether_common::I18nFormattedArg {
                    name: pf.name().to_str().unwrap_or("").to_string(),
                    kind: pf.kind().to_str().unwrap_or("").to_string(),
                    preset: pf.preset().to_str().unwrap_or("").to_string(),
                },
            ));
        } else if ptok.has_plural() {
            let pp = ptok.plural();
            let mut branches = std::collections::BTreeMap::new();
            for (k, v) in pp.branches() {
                if let Ok(key_str) = k.to_str() {
                    branches.insert(key_str.to_string(), proto_to_i18n_message(&v));
                }
            }
            tokens.push(aether_common::I18nToken::Plural(aether_common::I18nPlural {
                name: pp.name().to_str().unwrap_or("").to_string(),
                kind: pp.kind().to_str().unwrap_or("").to_string(),
                offset: pp.offset(),
                branches,
            }));
        } else if ptok.has_pound() {
            tokens.push(aether_common::I18nToken::Pound(ptok.pound()));
        } else if ptok.has_tag() {
            let pt = ptok.tag();
            tokens.push(aether_common::I18nToken::Tag(aether_common::I18nTag {
                name: pt.name().to_str().unwrap_or("").to_string(),
                children: proto_to_i18n_message(&pt.children()),
            }));
        }
    }
    aether_common::I18nMessage { tokens }
}

/// Extracts `UIScreen.messages` as a deterministic `BTreeMap<String, I18nMessage>`.
pub fn screen_messages_to_map(
    screen: &proto::UIScreenView<'_>,
) -> std::collections::BTreeMap<String, aether_common::I18nMessage> {
    let mut out = std::collections::BTreeMap::new();
    for (k, v) in screen.messages() {
        if let Ok(key_str) = k.to_str() {
            out.insert(key_str.to_string(), proto_to_i18n_message(&v));
        }
    }
    out
}

/// Replaces `UIScreen.messages` with `messages`.
pub fn set_screen_messages(
    screen: &mut proto::UIScreen,
    messages: &std::collections::BTreeMap<String, aether_common::I18nMessage>,
) {
    let mut map = screen.messages_mut();
    map.clear();
    for (k, v) in messages {
        map.insert(k.as_str(), i18n_message_to_proto(v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(v: serde_json::Value) -> serde_json::Value {
        let lit = json_to_literal_value(&v);
        literal_value_to_json(&lit.as_view())
    }

    #[test]
    fn structured_values_are_native_and_round_trip() {
        let v = json!({"items": [{"id": "007", "n": 1, "x": 1.5, "ok": true}], "empty": [], "o": {}});
        let lit = json_to_literal_value(&v);
        assert!(lit.has_struct_value());
        assert!(!lit.has_string_value());
        assert_eq!(round_trip(v.clone()), v);
    }

    #[test]
    fn json_looking_strings_stay_strings() {
        let lit = json_to_literal_value(&json!("[1,2]"));
        assert!(lit.has_string_value());
        assert_eq!(lit.string_value().to_str().unwrap(), "[1,2]");
    }

    #[test]
    fn ints_and_doubles_stay_distinct() {
        assert!(json_to_literal_value(&json!(3)).has_int_value());
        assert!(json_to_literal_value(&json!(3.0)).has_double_value());
    }

    #[test]
    fn replace_delta_is_sorted_and_typed() {
        let v = json!({"b": [1], "a": "x"});
        let delta = json_object_to_replace_delta(v.as_object().unwrap());
        let ops: Vec<_> = delta.operations().iter().collect();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].state_path().to_str().unwrap(), "a");
        assert_eq!(ops[1].state_path().to_str().unwrap(), "b");
        assert!(ops[1].value().has_list_value());
    }

    /// `(op, state_path, value as JSON)` of every operation.
    fn ops_of(delta: &proto::StateDelta) -> Vec<(&'static str, String, serde_json::Value)> {
        delta
            .operations()
            .iter()
            .map(|op| {
                let kind = match op.op() {
                    proto::PatchOpType::PatchOpAdd => "add",
                    proto::PatchOpType::PatchOpReplace => "replace",
                    _ => "other",
                };
                (
                    kind,
                    op.state_path().to_str().unwrap().to_string(),
                    literal_value_to_json(&op.value()),
                )
            })
            .collect()
    }

    fn op(kind: &'static str, path: &str, v: serde_json::Value) -> (&'static str, String, serde_json::Value) {
        (kind, path.to_string(), v)
    }

    #[test]
    fn null_is_unset_and_round_trips_nested() {
        let lit = json_to_literal_value(&json!(null));
        assert!(!lit.has_string_value());
        assert!(!lit.has_int_value() && !lit.has_double_value() && !lit.has_bool_value());
        assert!(!lit.has_list_value() && !lit.has_struct_value());
        assert_eq!(literal_value_to_json(&lit.as_view()), json!(null));
        let v = json!({"a": null, "l": [null, 1, {"b": null}]});
        assert_eq!(round_trip(v.clone()), v);
    }

    #[test]
    fn resource_append_takes_array_body_or_first_truthy_page() {
        let items = json!([{"id": 1}, {"id": 2}]);
        assert_eq!(
            ops_of(&resource_state_delta(&items, "feed", "feed.items", "")),
            vec![op("add", "feed.items", items.clone())]
        );
        // body[append_key] beats items/data/results.
        let body = json!({"feed.items": [1], "items": [2], "data": [3]});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "")),
            vec![op("add", "feed.items", json!([1]))]
        );
        // Falsy candidates are skipped; an empty array is truthy.
        let body = json!({"feed.items": null, "items": "", "data": [], "results": [9]});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "")),
            vec![op("add", "feed.items", json!([]))]
        );
        let body = json!({"items": 0, "results": [{"x": 1}]});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "")),
            vec![op("add", "feed.items", json!([{"x": 1}]))]
        );
        // A truthy non-array page is appended as is (pushed as one item).
        let body = json!({"items": {"k": 1}});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "")),
            vec![op("add", "feed.items", json!({"k": 1}))]
        );
    }

    #[test]
    fn resource_append_without_page_emits_nothing() {
        for body in [json!({"other": [1]}), json!({"items": null, "data": false}), json!("x"), json!(3)]
        {
            assert!(resource_state_delta(&body, "feed", "feed.items", "").operations().is_empty());
        }
    }

    #[test]
    fn resource_non_append_replaces_whole_body_at_id() {
        let body = json!({"b": 1, "a": [1, 2]});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "profile", "", "")),
            vec![op("replace", "profile", body.clone())]
        );
        let arr = json!([1, 2, 3]);
        assert_eq!(
            ops_of(&resource_state_delta(&arr, "nums", "", "")),
            vec![op("replace", "nums", arr.clone())]
        );
        assert!(resource_state_delta(&arr, "", "", "").operations().is_empty());
    }

    #[test]
    fn resource_cursor_mirrors_json_path() {
        // nextCursor wins when truthy.
        let body = json!({"items": [1], "nextCursor": "20", "cursor": "x", "c": "y"});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "c")),
            vec![op("add", "feed.items", json!([1])), op("replace", "c", json!("20"))]
        );
        // Falsy nextCursor falls through to cursor.
        let body = json!({"items": [1], "nextCursor": "", "cursor": 40});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "c")).last().cloned(),
            Some(op("replace", "c", json!(40)))
        );
        // Then body[cursor_key], even when null.
        let body = json!({"items": [1], "nextCursor": null, "c": null});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "c")).last().cloned(),
            Some(op("replace", "c", json!(null)))
        );
        // cursor_key named nextCursor: a null nextCursor is still written.
        let body = json!({"items": [1], "nextCursor": null});
        assert_eq!(
            ops_of(&resource_state_delta(&body, "feed", "feed.items", "nextCursor"))
                .last()
                .cloned(),
            Some(op("replace", "nextCursor", json!(null)))
        );
        // Absent everywhere, or a non-object body: no cursor op.
        let body = json!({"items": [1]});
        assert_eq!(ops_of(&resource_state_delta(&body, "feed", "feed.items", "c")).len(), 1);
        let arr = json!([1]);
        assert_eq!(ops_of(&resource_state_delta(&arr, "feed", "feed.items", "c")).len(), 1);
    }

    #[test]
    fn layout_response_bytes_carry_the_delta() {
        let delta = resource_state_delta(&json!({"items": [1]}), "f", "f.items", "");
        let bytes = layout_response_bytes_with_delta(delta).unwrap();
        let resp = proto::LayoutResponse::parse(&bytes).unwrap();
        assert!(resp.has_state_delta());
        assert_eq!(ops_of(&resp.state_delta().to_owned()), vec![op("add", "f.items", json!([1]))]);

        // An empty delta is still present on the wire.
        let bytes = layout_response_bytes_with_delta(proto::StateDelta::new()).unwrap();
        assert!(proto::LayoutResponse::parse(&bytes).unwrap().has_state_delta());
    }

    #[test]
    fn dynamic_state_delta_is_sorted_typed_and_skips_meta_keys() {
        let ds = json!({
            "news_feed": [{"id": "007", "n": 1}],
            "count": 5,
            "diagnostics": [{"code": "AE1"}],
            "sys": {"theme": "dark"},
            "sys.theme": "dark",
            "_aether_internal": 1,
            "flag": "on",
            "sys.experiments.beta": "on",
            "sys.experiments.": "no flag name",
        });
        let delta = dynamic_state_to_replace_delta(&serde_json::to_vec(&ds).unwrap()).unwrap();
        // Experiment flags are the one `sys.*` subtree that is route state:
        // only the server knows them.
        assert_eq!(
            ops_of(&delta),
            vec![
                op("replace", "count", json!(5)),
                op("replace", "flag", json!("on")),
                op("replace", "news_feed", json!([{"id": "007", "n": 1}])),
                op("replace", "sys.experiments.beta", json!("on")),
            ]
        );
        assert!(delta.operations().get(2).unwrap().value().has_list_value());

        assert!(dynamic_state_to_replace_delta(b"").unwrap().operations().is_empty());
        assert!(dynamic_state_to_replace_delta(b"null").unwrap().operations().is_empty());
        assert!(dynamic_state_to_replace_delta(b"[1]").is_err());
        assert!(dynamic_state_to_replace_delta(b"{nope").is_err());
    }

    fn screen_with_initial_state(entries: &[(&str, serde_json::Value)]) -> Vec<u8> {
        let mut screen = proto::UIScreen::new();
        for (k, v) in entries {
            screen.initial_state_mut().insert(*k, json_to_literal_value(v));
        }
        screen.serialize().unwrap().to_vec()
    }

    #[test]
    fn layout_state_delta_skips_keys_equal_in_screen_initial_state() {
        let visual_tree =
            screen_with_initial_state(&[("same", json!([1, 2])), ("changed", json!("old"))]);
        let ds = json!({"same": [1, 2], "changed": "new", "extra": {"a": 1}});
        let delta = layout_state_delta(&serde_json::to_vec(&ds).unwrap(), &visual_tree).unwrap();
        assert_eq!(
            ops_of(&delta),
            vec![op("replace", "changed", json!("new")), op("replace", "extra", json!({"a": 1}))]
        );
        // No (or an undecodable) screen filters nothing.
        let all = layout_state_delta(&serde_json::to_vec(&ds).unwrap(), &[]).unwrap();
        assert_eq!(all.operations().len(), 3);
    }

    #[test]
    fn attach_layout_state_delta_uses_the_responses_own_fields() {
        let mut resp = proto::LayoutResponse::new();
        resp.set_dynamic_state(br#"{"a": [1], "diagnostics": []}"#.to_vec());
        resp.set_visual_tree(screen_with_initial_state(&[]));
        assert_eq!(attach_layout_state_delta(&mut resp).unwrap(), 1);
        assert_eq!(ops_of(&resp.state_delta().to_owned()), vec![op("replace", "a", json!([1]))]);
        // dynamic_state is left as is.
        assert_eq!(resp.dynamic_state(), br#"{"a": [1], "diagnostics": []}"#);

        // Nothing to send: state_delta stays unset.
        let mut empty = proto::LayoutResponse::new();
        empty.set_dynamic_state(b"{}".to_vec());
        assert_eq!(attach_layout_state_delta(&mut empty).unwrap(), 0);
        assert!(!empty.has_state_delta());

        // Appends after existing operations.
        let mut pre = proto::LayoutResponse::new();
        pre.set_state_delta(resource_state_delta(&json!([0]), "z", "", ""));
        pre.set_dynamic_state(br#"{"a": 1}"#.to_vec());
        assert_eq!(attach_layout_state_delta(&mut pre).unwrap(), 1);
        assert_eq!(
            ops_of(&pre.state_delta().to_owned()),
            vec![op("replace", "z", json!([0])), op("replace", "a", json!(1))]
        );
    }

    #[test]
    fn i18n_message_proto_round_trip() {
        let mut branches = std::collections::BTreeMap::new();
        branches.insert(
            "=0".to_string(),
            aether_common::I18nMessage::literal("no items"),
        );
        branches.insert(
            "one".to_string(),
            aether_common::I18nMessage {
                tokens: vec![
                    aether_common::I18nToken::Pound(true),
                    aether_common::I18nToken::Literal(" item".to_string()),
                ],
            },
        );
        branches.insert(
            "other".to_string(),
            aether_common::I18nMessage {
                tokens: vec![
                    aether_common::I18nToken::Pound(true),
                    aether_common::I18nToken::Literal(" items for ".to_string()),
                    aether_common::I18nToken::Arg("name".to_string()),
                    aether_common::I18nToken::Literal(" at ".to_string()),
                    aether_common::I18nToken::FormattedArg(aether_common::I18nFormattedArg {
                        name: "price".to_string(),
                        kind: "number".to_string(),
                        preset: "currency:USD".to_string(),
                    }),
                ],
            },
        );
        let msg = aether_common::I18nMessage {
            tokens: vec![aether_common::I18nToken::Plural(aether_common::I18nPlural {
                name: "count".to_string(),
                kind: "cardinal".to_string(),
                offset: 1.0,
                branches,
            })],
        };
        let mut messages = std::collections::BTreeMap::new();
        messages.insert("cart.summary".to_string(), msg);

        let mut screen = proto::UIScreen::new();
        set_screen_messages(&mut screen, &messages);
        let bytes = screen.serialize().unwrap().to_vec();
        let decoded = proto::UIScreen::parse(&bytes).unwrap();
        let round_tripped = screen_messages_to_map(&decoded.as_view());
        assert_eq!(round_tripped, messages);
    }
}
