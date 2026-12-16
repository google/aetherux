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

//! Server/wire `StateDelta`, JSON response, and gRPC frame codecs.

use super::*;

/// Helper function to compute stable FNV-1a 64-bit hash for entity keys.
#[inline]
pub fn fnv1a_hash_64(key: &str) -> u64 {
    aether_common::fnv1a_64(key.as_bytes())
}

/// Converts a `LiteralValueView` into a `serde_json::Value` (the shared
/// `aether_literal_json` encoding: struct keys sorted, unset is `null`).
pub fn literal_value_to_json(v: &::layout_rust_proto::LiteralValueView<'_>) -> serde_json::Value {
    aether_literal_json::literal_value_to_json(v)
}

/// Converts a UPB `LiteralValueView` directly into a structured `EvaluatedValue`,
/// with no JSON round trip for `list_value` / `struct_value`. A `string_value`
/// is always a string, even when its text looks like JSON: producers encode
/// lists and objects natively (`conformance/STATE_SEMANTICS.md`).
pub fn literal_value_to_evaluated(
    v: &::layout_rust_proto::LiteralValueView<'_>,
) -> crate::ast_evaluator::EvaluatedValue {
    if v.has_list_value() {
        let items =
            v.list_value().items().iter().map(|item| literal_value_to_evaluated(&item)).collect();
        crate::ast_evaluator::EvaluatedValue::Array(items)
    } else if v.has_struct_value() {
        let mut obj = HashMap::new();
        for (k, val) in v.struct_value().fields() {
            if let Ok(key_str) = k.to_str() {
                obj.insert(key_str.to_string(), literal_value_to_evaluated(&val));
            }
        }
        crate::ast_evaluator::EvaluatedValue::Object(obj)
    } else if v.has_string_value() {
        crate::ast_evaluator::EvaluatedValue::String(
            v.string_value().to_str().unwrap_or("").to_string(),
        )
    } else if v.has_int_value() {
        crate::ast_evaluator::EvaluatedValue::Number(v.int_value() as f64)
    } else if v.has_double_value() {
        crate::ast_evaluator::EvaluatedValue::Number(v.double_value())
    } else if v.has_bool_value() {
        crate::ast_evaluator::EvaluatedValue::Boolean(v.bool_value())
    } else {
        crate::ast_evaluator::EvaluatedValue::Null
    }
}

/// The inverse of [`literal_value_to_evaluated`]: a number becomes a
/// `double_value` and `Null` a value with nothing set, so the round trip is
/// exact.
pub fn evaluated_to_literal_value(
    v: &crate::ast_evaluator::EvaluatedValue,
) -> ::layout_rust_proto::LiteralValue {
    use crate::ast_evaluator::EvaluatedValue as V;
    let mut out = ::layout_rust_proto::LiteralValue::new();
    match v {
        V::String(s) => out.set_string_value(s.as_str()),
        V::Number(n) => out.set_double_value(*n),
        V::Boolean(b) => out.set_bool_value(*b),
        V::Null => {}
        V::Array(items) => {
            let mut list = ::layout_rust_proto::LiteralList::new();
            for item in items {
                list.items_mut().push(evaluated_to_literal_value(item));
            }
            out.set_list_value(list);
        }
        V::Object(fields) => {
            let mut s = ::layout_rust_proto::LiteralStruct::new();
            for (k, item) in fields {
                s.fields_mut().insert(k.as_str(), evaluated_to_literal_value(item));
            }
            out.set_struct_value(s);
        }
    }
    out
}

/// Extracts a structured `EvaluatedValue` from a `StatePatchOperationView`.
/// With no `value` set, an `entity_proto` of a registered message type
/// (`entity_proto_type`) decodes to an object, else `raw_value_json` is read.
pub fn patch_op_value_to_evaluated(
    op: &::layout_rust_proto::StatePatchOperationView<'_>,
) -> crate::ast_evaluator::EvaluatedValue {
    let v = op.value();
    if v.has_list_value()
        || v.has_struct_value()
        || v.has_string_value()
        || v.has_int_value()
        || v.has_double_value()
        || v.has_bool_value()
    {
        literal_value_to_evaluated(&v)
    } else if let Some(obj) = patch_op_proto_object(op) {
        obj
    } else if !op.raw_value_json().is_empty() {
        let raw = std::str::from_utf8(op.raw_value_json()).unwrap_or_default();
        crate::ast_evaluator::decode_state_value(raw.to_string())
    } else {
        crate::ast_evaluator::EvaluatedValue::Null
    }
}

/// The object a state op's `entity_proto` decodes to, when it names a
/// registered message (`entity_proto_type`). `None` when it names none, or the
/// bytes are malformed (with a warning).
fn patch_op_proto_object(
    op: &::layout_rust_proto::StatePatchOperationView<'_>,
) -> Option<crate::ast_evaluator::EvaluatedValue> {
    if op.entity_proto_type().is_empty() {
        return None;
    }
    let schema = crate::proto_schema::op_message(op)?;
    match crate::proto_wire::decode_object(&schema, op.entity_proto()) {
        Ok(obj) => Some(crate::ast_evaluator::EvaluatedValue::Object(obj)),
        Err(e) => {
            aether_warn!(
                "[StateDelta] Cannot decode entity_proto as '{}': {}",
                schema.full_name,
                e
            );
            None
        }
    }
}

/// Coerces any `LiteralValueView` variant to `String`; `list_value` and
/// `struct_value` become JSON text.
///
/// Doubles are formatted with ECMA-262 `Number::toString` semantics
/// (`js_number_to_string`) so that a value written into the string-keyed state
/// store is byte-identical regardless of whether it arrived as a proto literal,
/// a CEL `value_expr` result, a Boa script result, or the web renderer. This
/// matters because state comparisons and repeater `<items>.length` parsing are
/// string-based: `3.0` must become `"3"`, `-0.0` → `"0"`, `1e21` → `"1e+21"`.
pub fn literal_value_to_string(v: &::layout_rust_proto::LiteralValueView<'_>) -> String {
    if v.has_list_value() || v.has_struct_value() {
        literal_value_to_json(v).to_string()
    } else if v.has_string_value() {
        v.string_value().to_str().unwrap_or("").to_string()
    } else if v.has_int_value() {
        format!("{}", v.int_value())
    } else if v.has_double_value() {
        crate::ast_evaluator::js_number_to_string(v.double_value())
    } else if v.has_bool_value() {
        format!("{}", v.bool_value())
    } else {
        "".to_string()
    }
}

/// Extracts string value from `StatePatchOperationView`, falling back to `raw_value_json` when
/// `value` is empty.
pub fn patch_op_value_to_string(op: &::layout_rust_proto::StatePatchOperationView<'_>) -> String {
    let val = literal_value_to_string(&op.value());
    if !val.is_empty() {
        val
    } else if !op.raw_value_json().is_empty() {
        std::str::from_utf8(op.raw_value_json()).unwrap_or_default().to_string()
    } else {
        String::new()
    }
}

/// Converts a JSON server-action response body into flat state-store updates.
///
/// Mirrors what the web runtime does with the same response (`rpc.ts` and
/// `applyStateDelta` in `state.ts`), restricted to what a flat string store
/// can hold:
///
/// * The delta is `state_delta` (or `stateDelta`) when present, else the whole body.
/// * A delta shaped `{"operations": [...]}` (or a bare array of operations) is RFC 6902-style: each
///   `replace` op writes its `value` to its `state_path` (or `path`), with a leading `/` and
///   `state.` prefix dropped. Other verbs and entity/set/session/storage targets have no flat-store
///   equivalent here and are skipped.
/// * Any other object is merged key by key.
///
/// Values are stringified the way the store holds them: strings as-is,
/// numbers and booleans in their JS spelling, `null` as empty, and objects and
/// arrays as JSON text.
///
/// Returns an error when the body is not JSON, or is JSON that is neither an
/// object nor an array (a bare scalar has no keys to apply).
pub fn json_response_state_updates(body: &str) -> Result<Vec<(String, String)>, String> {
    let mut updates = Vec::new();
    for_each_response_state_value(body, &mut |key, value| {
        updates.push((key.to_string(), json_value_to_state_string(value)));
    })?;
    Ok(updates)
}

/// Encodes `data` as standard RFC 4648 base64 (`+`, `/`, `=`).
pub fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decodes a standard (`+`, `/`) or URL-safe (`-`, `_`) base64 string, with or
/// without `=` padding, ignoring ASCII whitespace.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut sextets = Vec::with_capacity(input.len());
    let mut saw_padding = false;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_padding = true;
            continue;
        }
        if saw_padding {
            return Err("invalid base64: non-padding character after '='".to_string());
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err(format!("invalid base64 byte 0x{b:02x}")),
        };
        sextets.push(val);
    }
    if sextets.len() % 4 == 1 {
        return Err("invalid base64 length".to_string());
    }
    let mut out = Vec::with_capacity(sextets.len() * 3 / 4);
    for chunk in sextets.chunks(4) {
        let s0 = chunk[0] as u32;
        let s1 = chunk[1] as u32;
        out.push(((s0 << 2) | (s1 >> 4)) as u8);
        if chunk.len() > 2 {
            let s2 = chunk[2] as u32;
            out.push((((s1 & 0x0F) << 4) | (s2 >> 2)) as u8);
            if chunk.len() > 3 {
                let s3 = chunk[3] as u32;
                out.push((((s2 & 0x03) << 6) | s3) as u8);
            }
        }
    }
    Ok(out)
}

/// Returns `true` when `patch` carries a structurally complete `InsertNode`,
/// `UpdateNode`, or `RemoveNode` operation.
pub fn is_valid_tree_patch(patch: ::layout_rust_proto::TreePatchView<'_>) -> bool {
    (patch.has_insert() && patch.insert().has_node())
        || (patch.has_update() && !patch.update().node_id().is_empty() && patch.update().has_node())
        || (patch.has_remove() && !patch.remove().node_id().is_empty())
}

/// Returns `true` when `patches` is non-empty and every entry is a valid [`TreePatchView`].
pub fn is_valid_tree_patches(patches: ::layout_rust_proto::TreePatchesView<'_>) -> bool {
    !patches.patches().is_empty() && patches.patches().iter().all(is_valid_tree_patch)
}

/// Returns `true` when `map` carries a tree-patch envelope field (`tree_patches_proto`,
/// `treePatchesProto`, `tree_patches`, `treePatches`, `web_patches`, or `webPatches`).
pub(crate) fn has_tree_patches_envelope(map: &serde_json::Map<String, serde_json::Value>) -> bool {
    [
        "tree_patches_proto",
        "treePatchesProto",
        "tree_patches",
        "treePatches",
        "web_patches",
        "webPatches",
    ]
    .iter()
    .any(|k| map.get(*k).is_some_and(|v| v.is_string() || v.is_object() || v.is_array()))
}

/// Extracts and decodes `tree_patches_proto` (and optional `route_styles_proto`)
/// from a parsed JSON response or push message object.
///
/// Looks for `tree_patches_proto` / `treePatchesProto` at the top level of `map`
/// or nested inside a `tree_patches` / `treePatches` / `web_patches` / `webPatches`
/// sub-object. Accepts a base64-encoded `TreePatches`, `ActionResponse`, or
/// `LayoutResponse` protobuf message.
pub fn decode_tree_patches_from_json_map(
    map: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<(proto::TreePatches, Option<proto::StyleTable>)>, String> {
    let nested_obj = ["tree_patches", "treePatches", "web_patches", "webPatches"]
        .iter()
        .find_map(|k| map.get(*k).and_then(|v| v.as_object()));
    let b64_val =
        map.get("tree_patches_proto").or_else(|| map.get("treePatchesProto")).or_else(|| {
            nested_obj
                .and_then(|n| n.get("tree_patches_proto").or_else(|| n.get("treePatchesProto")))
        });
    let Some(b64_val) = b64_val else {
        return Ok(None);
    };
    if b64_val.is_null() {
        return Ok(None);
    }
    let Some(b64_str) = b64_val.as_str() else {
        return Err("tree_patches_proto is not a string".to_string());
    };
    if b64_str.trim().is_empty() {
        return Ok(None);
    }
    let bytes = base64_decode(b64_str)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let explicit_route_styles = map
        .get("route_styles_proto")
        .or_else(|| map.get("routeStylesProto"))
        .or_else(|| {
            nested_obj
                .and_then(|n| n.get("route_styles_proto").or_else(|| n.get("routeStylesProto")))
        })
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let rs_bytes = base64_decode(s)?;
            proto::StyleTable::parse(&rs_bytes)
                .map_err(|e| format!("invalid route_styles_proto: {e:?}"))
        })
        .transpose()?;

    if let Ok(ar) = proto::ActionResponse::parse(&bytes) {
        if ar.has_tree_patches() && is_valid_tree_patches(ar.tree_patches()) {
            let rs = explicit_route_styles
                .or_else(|| ar.has_route_styles().then(|| ar.route_styles().to_owned()));
            return Ok(Some((ar.tree_patches().to_owned(), rs)));
        }
    }
    if let Ok(lr) = proto::LayoutResponse::parse(&bytes) {
        if lr.has_tree_patches() && is_valid_tree_patches(lr.tree_patches()) {
            let rs = explicit_route_styles
                .or_else(|| lr.has_route_styles().then(|| lr.route_styles().to_owned()));
            return Ok(Some((lr.tree_patches().to_owned(), rs)));
        }
    }
    let tp = proto::TreePatches::parse(&bytes)
        .map_err(|e| format!("invalid tree_patches_proto: {e:?}"))?;
    if !is_valid_tree_patches(tp.as_view()) {
        return Err("tree_patches_proto contains no valid TreePatch operations".to_string());
    }
    Ok(Some((tp, explicit_route_styles)))
}

/// Parses `body` as a JSON object and decodes any `tree_patches_proto` it carries.
pub fn decode_tree_patches_from_json_str(
    body: &str,
) -> Result<Option<(proto::TreePatches, Option<proto::StyleTable>)>, String> {
    if !body.contains("tree_patches_proto") && !body.contains("treePatchesProto") {
        return Ok(None);
    }
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON payload: {e}"))?;
    let serde_json::Value::Object(map) = &root else {
        return Ok(None);
    };
    decode_tree_patches_from_json_map(map)
}

/// The value a server action binds to its `target_key` / `target_binding`
/// when its JSON `body` is a state or tree-patch envelope: an object whose
/// `state_delta` (or `stateDelta`) is an object or array, or that carries a
/// tree-patch envelope (`tree_patches_proto` / `tree_patches` / `web_patches`),
/// the server's own patch, which applies whether or not the action binds a value
/// (`conformance/STATE_SEMANTICS.md` §20). The value is the envelope's
/// `result`, stringified the way the store holds values, or the whole body
/// when it has none -- the JSON form of `ActionResponse.result`.
///
/// `None` when `body` is not an envelope (a plain object, an array, a scalar,
/// or not JSON): the whole body is then the bound value and nothing else
/// applies. A body that never spells any envelope key is not parsed.
pub fn json_response_envelope_value(body: &str) -> Option<String> {
    if !body.contains("state_delta")
        && !body.contains("stateDelta")
        && !body.contains("tree_patches")
        && !body.contains("treePatches")
        && !body.contains("web_patches")
        && !body.contains("webPatches")
    {
        return None;
    }
    let serde_json::Value::Object(map) = serde_json::from_str::<serde_json::Value>(body).ok()?
    else {
        return None;
    };
    let delta = map.get("state_delta").or_else(|| map.get("stateDelta"));
    let has_delta = delta.is_some_and(|d| d.is_object() || d.is_array());
    if !has_delta && !has_tree_patches_envelope(&map) {
        return None;
    }
    Some(map.get("result").map_or_else(|| body.to_string(), json_value_to_state_string))
}

/// Encodes a JSON server-action response body as a `StateDelta`: the writes
/// [`json_response_state_updates`] would make, as `REPLACE` operations on
/// `state_path` with typed values ([`json_value_to_literal_value`]). A store
/// that applies the delta therefore holds the same `(key, value)` strings the
/// JSON body puts in web's, which is what makes an `ActionResponse` whose
/// `state_delta` is this delta the gRPC equivalent of the JSON body. Verbs
/// other than `replace` and entity, set, session and storage targets are
/// dropped, as the JSON reader drops them.
///
/// Returns the error [`json_response_state_updates`] would return.
pub fn json_response_state_delta(body: &str) -> Result<proto::StateDelta, String> {
    let mut delta = proto::StateDelta::new();
    {
        let mut ops = delta.operations_mut();
        for_each_response_state_value(body, &mut |key, value| {
            let mut op = proto::StatePatchOperation::new();
            op.set_op(proto::PatchOpType::PatchOpReplace);
            op.set_state_path(key);
            op.set_value(json_value_to_literal_value(value));
            ops.push(op);
        })?;
    }
    Ok(delta)
}

/// `Accept` header native clients send on HTTP+JSON server-action requests.
pub const SERVER_ACTION_ACCEPT: &str = "application/json";
/// `Content-Type` header native clients send on HTTP+JSON server-action requests.
pub const SERVER_ACTION_JSON_REQUEST_CONTENT_TYPE: &str = "application/json; charset=utf-8";
/// `Content-Type` and `Accept` of a gRPC server-action request.
pub const GRPC_CONTENT_TYPE: &str = "application/grpc+proto";

/// Media types that identify a binary protobuf payload across requests and responses.
pub(crate) const PROTO_MEDIA_TYPES: &[&str] =
    &["application/x-protobuf", "application/protobuf", "application/octet-stream"];

/// The media type of a `Content-Type` value: parameters dropped, lowercased.
pub(crate) fn media_type(content_type: &str) -> String {
    content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
}

/// Returns `true` when `content_type` (ignoring parameters such as `; charset=binary`)
/// names a protobuf binary payload.
pub fn is_protobuf_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return false;
    };
    let media_type = media_type(raw);
    PROTO_MEDIA_TYPES.iter().any(|t| media_type == *t)
}

/// Returns `true` when `content_type` names a binary gRPC body:
/// `application/grpc` and `application/grpc-web`, bare or with a `+proto`
/// suffix. The base64 `application/grpc-web-text` is not one of them.
pub fn is_grpc_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return false;
    };
    matches!(
        media_type(raw).as_str(),
        "application/grpc"
            | "application/grpc+proto"
            | "application/grpc-web"
            | "application/grpc-web+proto"
    )
}

/// Serializes a string-to-string map as an RFC 8259 JSON object with keys sorted
/// in UTF-16 code-unit order so output is deterministic across platforms.
pub fn encode_json_string_map<I, K, V>(entries: I) -> String
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<str>,
    V: AsRef<str>,
{
    let mut pairs: Vec<(String, String)> = entries
        .into_iter()
        .map(|(k, v)| (k.as_ref().to_string(), v.as_ref().to_string()))
        .collect();
    pairs.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    let mut out = String::with_capacity(pairs.len() * 16 + 2);
    out.push('{');
    for (idx, (k, v)) in pairs.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        if let Ok(escaped_k) = serde_json::to_string(k) {
            out.push_str(&escaped_k);
        }
        out.push(':');
        if let Ok(escaped_v) = serde_json::to_string(v) {
            out.push_str(&escaped_v);
        }
    }
    out.push('}');
    out
}

/// Encodes the `FormData` request of `AetherActionService.SubmitAction`: the
/// string-to-string action fields, the logical action URL (`FormData.action`,
/// which a single `SubmitAction` handler dispatches on) and the optimistic
/// rollback ID (empty when the action has none).
pub fn encode_form_data_proto<I, K, V>(
    action: &str,
    rollback_id: &str,
    entries: I,
) -> Result<Vec<u8>, String>
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<str>,
    V: AsRef<str>,
{
    let mut form = proto::FormData::new();
    form.set_action(action);
    form.set_rollback_id(rollback_id);
    {
        let mut fields = form.fields_mut();
        for (k, v) in entries {
            let mut lv = ::layout_rust_proto::LiteralValue::new();
            lv.set_string_value(v.as_ref());
            fields.insert(k.as_ref(), lv);
        }
    }
    form.serialize().map_err(|_| "failed to serialize FormData".to_string())
}

/// Length of a gRPC message prefix: a flag byte and a big-endian `u32` length.
pub const GRPC_FRAME_HEADER_LEN: usize = 5;
/// Prefix flag bit of a compressed message (`grpc-encoding`), which Aether
/// neither sends nor accepts.
pub(crate) const GRPC_FLAG_COMPRESSED: u8 = 0x01;
/// Prefix flag bit of a gRPC-Web trailer frame (the trailers as HTTP/1 header
/// lines, sent in the body because a browser cannot read HTTP/2 trailers).
pub(crate) const GRPC_FLAG_TRAILERS: u8 = 0x80;

/// gRPC status codes Aether produces itself (the rest come from servers).
pub const GRPC_STATUS_OK: i32 = 0;
pub const GRPC_STATUS_UNKNOWN: i32 = 2;
pub const GRPC_STATUS_INTERNAL: i32 = 13;

/// Wraps one serialized message in the gRPC length prefix (uncompressed).
pub fn encode_grpc_frame(message: &[u8]) -> Result<Vec<u8>, String> {
    let len = u32::try_from(message.len()).map_err(|_| {
        format!("gRPC message of {} bytes exceeds the 4 GiB frame limit", message.len())
    })?;
    let mut frame = Vec::with_capacity(GRPC_FRAME_HEADER_LEN + message.len());
    frame.push(0);
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(message);
    Ok(frame)
}

/// A unary gRPC (or gRPC-Web) response body, unframed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrpcResponseBody {
    /// The response message, `None` when the body carries no data frame
    /// (a trailers-only error).
    pub message: Option<Vec<u8>>,
    /// `grpc-status` from a gRPC-Web trailer frame.
    pub status: Option<i32>,
    /// `grpc-message` from a gRPC-Web trailer frame, percent-decoded.
    pub status_message: String,
}

/// Splits a unary gRPC response body into its message and (for gRPC-Web) the
/// status in its trailer frame. HTTP/2 gRPC carries the status in HTTP
/// trailers instead, which the client reads and passes alongside.
///
/// Errors on a truncated frame, a compressed message, a second data frame
/// (a unary response has one message) or a data frame after the trailers.
pub fn decode_grpc_response_body(body: &[u8]) -> Result<GrpcResponseBody, String> {
    let mut out = GrpcResponseBody::default();
    let mut saw_trailers = false;
    let mut rest = body;
    while !rest.is_empty() {
        if rest.len() < GRPC_FRAME_HEADER_LEN {
            return Err(format!("truncated gRPC frame header ({} bytes)", rest.len()));
        }
        let flags = rest[0];
        let len = u32::from_be_bytes([rest[1], rest[2], rest[3], rest[4]]) as usize;
        let payload_end = GRPC_FRAME_HEADER_LEN
            .checked_add(len)
            .filter(|end| *end <= rest.len())
            .ok_or_else(|| {
            format!(
                "truncated gRPC frame: {len} bytes declared, {} present",
                rest.len() - GRPC_FRAME_HEADER_LEN
            )
        })?;
        let payload = &rest[GRPC_FRAME_HEADER_LEN..payload_end];
        rest = &rest[payload_end..];
        if flags & GRPC_FLAG_TRAILERS != 0 {
            saw_trailers = true;
            let text = String::from_utf8_lossy(payload);
            for line in text.split("\r\n").flat_map(|l| l.split('\n')) {
                let Some((name, value)) = line.split_once(':') else { continue };
                let value = value.trim();
                match name.trim().to_ascii_lowercase().as_str() {
                    "grpc-status" => {
                        out.status = Some(value.parse::<i32>().map_err(|_| {
                            format!("invalid grpc-status `{value}` in gRPC-Web trailers")
                        })?)
                    }
                    "grpc-message" => out.status_message = percent_decode_grpc_message(value),
                    _ => {}
                }
            }
            continue;
        }
        if flags & GRPC_FLAG_COMPRESSED != 0 {
            return Err("compressed gRPC messages are not supported".to_string());
        }
        if saw_trailers {
            return Err("gRPC data frame after the trailers".to_string());
        }
        if out.message.is_some() {
            return Err("unary gRPC response carries more than one message".to_string());
        }
        out.message = Some(payload.to_vec());
    }
    Ok(out)
}

/// Decodes a `grpc-message` value: UTF-8 with `%XX` escapes. A malformed
/// escape is kept as written, as the gRPC spec asks.
pub fn percent_decode_grpc_message(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Types one JSON value as a `LiteralValue` (the shared `aether_literal_json`
/// encoding: arrays and objects as native `LiteralList` / `LiteralStruct`).
pub fn json_value_to_literal_value(value: &serde_json::Value) -> proto::LiteralValue {
    aether_literal_json::json_to_literal_value(value)
}

/// One flat-store state mutation decoded from a `/_aether/api/v1/subscribe` push payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushStateOp {
    /// Overwrites `key` via standard state write semantics (`set_state`).
    Replace(String, String),
    /// Overwrites `key` as a typed plain string (skipping JSON decoding), produced when an
    /// `AppendText` coalesces onto an earlier `Replace` for the same key.
    ReplaceText(String, String),
    /// Appends a non-empty UTF-8 text chunk onto `key` in place.
    AppendText(String, String),
}

/// Turns one `/_aether/api/v1/subscribe` event payload into flat state operations, supporting both
/// `replace` (`patch_op_replace`) and `append_text` (`patch_op_append_text`) inside `state_delta` /
/// `stateDelta` / `patch` / `operations`, plus `dynamic_state` key-value writes.
///
/// Empty `append_text` chunks and entity/set/session/storage targets are skipped. Returns an error
/// when the payload is not a JSON object.
pub fn push_message_state_ops(body: &str) -> Result<Vec<PushStateOp>, String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON push payload: {e}"))?;
    let serde_json::Value::Object(map) = &root else {
        return Err("JSON push payload is not an object".to_string());
    };
    let mut ops_out = Vec::new();
    let operations = ["state_delta", "stateDelta", "patch", "operations"]
        .iter()
        .find_map(|key| map.get(*key).and_then(|v| v.as_array()));
    if let Some(ops) = operations {
        for_each_push_state_operation(ops, &mut |op| ops_out.push(op));
    }
    if let Some(serde_json::Value::Object(dynamic_state)) = map.get("dynamic_state") {
        for (key, value) in dynamic_state {
            ops_out.push(PushStateOp::Replace(key.clone(), json_value_to_state_string(value)));
        }
    }
    Ok(ops_out)
}

/// Coalesces consecutive operations targeting the same key while preserving strict FIFO semantics:
/// - `Replace` discards any earlier pending operation for the same key.
/// - `AppendText` following `Replace` / `ReplaceText` folds into `ReplaceText`.
/// - `AppendText` following `AppendText` concatenates onto the existing chunk in place.
/// - Empty `AppendText` chunks are dropped.
pub fn coalesce_push_state_ops(ops: Vec<PushStateOp>) -> Vec<PushStateOp> {
    if ops.is_empty() {
        return ops;
    }
    let mut index_by_key: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(ops.len());
    let mut out: Vec<PushStateOp> = Vec::with_capacity(ops.len());
    for op in ops {
        match op {
            PushStateOp::Replace(key, value) => {
                if let Some(&idx) = index_by_key.get(&key) {
                    out[idx] = PushStateOp::Replace(key, value);
                } else {
                    index_by_key.insert(key.clone(), out.len());
                    out.push(PushStateOp::Replace(key, value));
                }
            }
            PushStateOp::ReplaceText(key, value) => {
                if let Some(&idx) = index_by_key.get(&key) {
                    out[idx] = PushStateOp::ReplaceText(key, value);
                } else {
                    index_by_key.insert(key.clone(), out.len());
                    out.push(PushStateOp::ReplaceText(key, value));
                }
            }
            PushStateOp::AppendText(key, chunk) => {
                if chunk.is_empty() {
                    continue;
                }
                if let Some(&idx) = index_by_key.get(&key) {
                    match &mut out[idx] {
                        PushStateOp::Replace(_, prev) => {
                            let mut combined = std::mem::take(prev);
                            combined.push_str(&chunk);
                            out[idx] = PushStateOp::ReplaceText(key, combined);
                        }
                        PushStateOp::ReplaceText(_, prev) | PushStateOp::AppendText(_, prev) => {
                            prev.push_str(&chunk);
                        }
                    }
                } else {
                    index_by_key.insert(key.clone(), out.len());
                    out.push(PushStateOp::AppendText(key, chunk));
                }
            }
        }
    }
    out
}

/// Turns one `/_aether/api/v1/subscribe` event payload into flat state updates.
///
/// Mirrors the web runtime's `handlePushMessage` (`plugins/sse.ts`): an array
/// under `state_delta`, `patch` or `operations` is RFC 6902-style and is read
/// with the same rules as [`json_response_state_updates`]; a `dynamic_state`
/// object is merged key by key. Unlike a server-action response, the envelope
/// itself is never merged: a signal such as `{"event":"connected","channel":..}`
/// or `{"reload":true}` yields no updates at all, which is what lets both mobile
/// clients hand every `message` / `state` / `state_delta` event to this function
/// without first deciding whether it carries state.
///
/// Returns an error when the payload is not a JSON object.
pub fn push_message_state_updates(body: &str) -> Result<Vec<(String, String)>, String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON push payload: {e}"))?;
    let serde_json::Value::Object(map) = &root else {
        return Err("JSON push payload is not an object".to_string());
    };
    let mut updates = Vec::new();
    let operations = ["state_delta", "stateDelta", "patch", "operations"]
        .iter()
        .find_map(|key| map.get(*key).and_then(|v| v.as_array()));
    if let Some(ops) = operations {
        for_each_replace_operation(ops, &mut |key, value| {
            updates.push((key.to_string(), json_value_to_state_string(value)));
        });
    }
    if let Some(serde_json::Value::Object(dynamic_state)) = map.get("dynamic_state") {
        for (key, value) in dynamic_state {
            updates.push((key.clone(), json_value_to_state_string(value)));
        }
    }
    Ok(updates)
}

/// Merges one flat JSON object into state updates key by key, with no envelope
/// interpretation at all: `{"a": 1, "state_delta": [..]}` yields `a = "1"` and
/// `state_delta = "[..]"`. This is what the web runtime and the iOS client do
/// with a layout-authored object such as an `optimistic_state` expression that
/// evaluated to a map; Android has no JSON parser of its own and reads it here.
///
/// Returns an error when the body is not a JSON object.
pub fn flat_object_state_updates(body: &str) -> Result<Vec<(String, String)>, String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON object: {e}"))?;
    let serde_json::Value::Object(map) = &root else {
        return Err("JSON body is not an object".to_string());
    };
    Ok(map.iter().map(|(key, value)| (key.clone(), json_value_to_state_string(value))).collect())
}

/// Calls `emit(key, value)` for each flat write a JSON server-action response
/// `body` names, in order: the one reading of the response's shape (see
/// [`json_response_state_updates`]) that the string reader and the typed
/// encoder [`json_response_state_delta`] share, so the two can never disagree
/// on which keys a body writes.
pub(crate) fn for_each_response_state_value(
    body: &str,
    emit: &mut dyn FnMut(&str, &serde_json::Value),
) -> Result<(), String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON response: {e}"))?;
    let delta = match &root {
        serde_json::Value::Object(map) => {
            if let Some(d) = map.get("state_delta").or_else(|| map.get("stateDelta")) {
                d
            } else if has_tree_patches_envelope(map) {
                return Ok(());
            } else {
                &root
            }
        }
        serde_json::Value::Array(_) => &root,
        _ => return Err("JSON response is neither an object nor an array".to_string()),
    };

    let operations = match delta {
        serde_json::Value::Array(ops) => Some(ops),
        serde_json::Value::Object(map) => map.get("operations").and_then(|o| o.as_array()),
        _ => None,
    };
    if let Some(ops) = operations {
        for_each_replace_operation(ops, emit);
    } else if let serde_json::Value::Object(map) = delta {
        for (raw_key, value) in map {
            let key = raw_key.trim_start_matches('/');
            if !key.is_empty() {
                emit(key, value);
            }
        }
    }
    Ok(())
}

pub(crate) fn for_each_push_state_operation(
    ops: &[serde_json::Value],
    emit: &mut dyn FnMut(PushStateOp),
) {
    static NULL: serde_json::Value = serde_json::Value::Null;
    for op in ops {
        let Some(op) = op.as_object() else { continue };
        // Web routes these targets to the entity arena, session and
        // storage; none of them is the flat screen-state store.
        if ["entity_id", "set_id", "session_path", "storage_path"]
            .iter()
            .any(|target| op.contains_key(*target))
        {
            continue;
        }
        let verb = op.get("op").and_then(|v| v.as_str()).unwrap_or("replace");
        let is_replace =
            verb.eq_ignore_ascii_case("replace") || verb.eq_ignore_ascii_case("patch_op_replace");
        let is_append_text = verb.eq_ignore_ascii_case("append_text")
            || verb.eq_ignore_ascii_case("patch_op_append_text");
        if !is_replace && !is_append_text {
            continue;
        }
        let Some(path) = op.get("state_path").or_else(|| op.get("path")).and_then(|p| p.as_str())
        else {
            continue;
        };
        let key = path.trim_start_matches('/');
        let key = key.strip_prefix("state.").unwrap_or(key);
        if key.is_empty() {
            continue;
        }
        let val_str = json_value_to_state_string(op.get("value").unwrap_or(&NULL));
        if is_replace {
            emit(PushStateOp::Replace(key.to_string(), val_str));
        } else if !val_str.is_empty() {
            emit(PushStateOp::AppendText(key.to_string(), val_str));
        }
    }
}

/// Calls `emit(key, value)` for each flat-store write named by RFC 6902-style
/// `ops`.
///
/// Each `replace` (or `patch_op_replace`) op writes its `value` (`null` when
/// absent) to its `state_path` (or `path`), with a leading `/` and `state.`
/// prefix dropped. Other verbs and entity/set/session/storage targets have no
/// flat-store equivalent here and are skipped.
pub(crate) fn for_each_replace_operation(
    ops: &[serde_json::Value],
    emit: &mut dyn FnMut(&str, &serde_json::Value),
) {
    static NULL: serde_json::Value = serde_json::Value::Null;
    for op in ops {
        let Some(op) = op.as_object() else { continue };
        // Web routes these targets to the entity arena, session and
        // storage; none of them is the flat screen-state store.
        if ["entity_id", "set_id", "session_path", "storage_path"]
            .iter()
            .any(|target| op.contains_key(*target))
        {
            continue;
        }
        let verb = op.get("op").and_then(|v| v.as_str()).unwrap_or("replace");
        if !(verb.eq_ignore_ascii_case("replace") || verb.eq_ignore_ascii_case("patch_op_replace"))
        {
            continue;
        }
        let Some(path) = op.get("state_path").or_else(|| op.get("path")).and_then(|p| p.as_str())
        else {
            continue;
        };
        let key = path.trim_start_matches('/');
        let key = key.strip_prefix("state.").unwrap_or(key);
        if key.is_empty() {
            continue;
        }
        emit(key, op.get("value").unwrap_or(&NULL));
    }
}

/// Stringifies one JSON value the way the flat state store holds values.
pub(crate) fn json_value_to_state_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => crate::ast_evaluator::js_number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        },
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => value.to_string(),
    }
}
