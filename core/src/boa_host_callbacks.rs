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

//! Native plugin capability checks, ICU/i18n host callbacks, and 2D canvas recording.

#![allow(dead_code)]
use super::*;

/// Plugins every namespace may call regardless of its allowlist.
///
/// `timer` backs `setTimeout`/`clearTimeout` and `system` carries
/// `Aether.refresh()`. Both are handled by the shell itself, neither reaches a
/// device capability or the network, and every compiled screen uses them, so
/// requiring each route to list them would only teach authors to allowlist
/// by reflex.
#[cfg(feature = "boa_scripting")]
pub(crate) const ALWAYS_ALLOWED_PLUGINS: &[&str] = &["timer", "system", "i18n"];

/// Whether an untrusted namespace may invoke `plugin.method`.
///
/// Fail-closed: an empty allowlist permits nothing beyond
/// `ALWAYS_ALLOWED_PLUGINS`. The previous shape treated an empty list as
/// "allow everything", which turned a route that simply forgot to declare its
/// capabilities into one with all of them.
#[cfg(feature = "boa_scripting")]
pub(crate) fn plugin_allowed(allowed_rpc: &[String], plugin: &str, method: &str) -> bool {
    if ALWAYS_ALLOWED_PLUGINS.contains(&plugin)
        || (plugin == "sse" && method == "unsubscribe")
        || (plugin == "http" && method == "abort")
        || (plugin == "router"
            && matches!(method, "updateLocation" | "locationSubscribe" | "locationUnsubscribe"))
    {
        return true;
    }
    allowed_rpc.iter().any(|p| {
        p == plugin
            || p.split_once('.').map_or(false, |(allowed_plugin, allowed_method)| {
                allowed_plugin == plugin && allowed_method == method
            })
    })
}

/// Returns the `(plugin, method)` capability pair a typed [`PluginCall`] represents.
pub fn plugin_call_capability(call: &PluginCall) -> (&'static str, &'static str) {
    use crate::layout_proto::plugin_call::RequestOneof;
    match call.request() {
        RequestOneof::RouterPush(_) => ("router", "push"),
        RequestOneof::RouterReplace(_) => ("router", "replace"),
        RequestOneof::RouterPop(_) => ("router", "pop"),
        RequestOneof::RouterReload(_) => ("router", "reload"),
        RequestOneof::RouterUpdateLocation(_) => ("router", "updateLocation"),
        RequestOneof::RouterLocationSubscribe(_) => ("router", "locationSubscribe"),
        RequestOneof::RouterLocationUnsubscribe(_) => ("router", "locationUnsubscribe"),
        RequestOneof::SystemRefresh(_) => ("system", "refresh"),
        RequestOneof::OpenUrl(_) => ("open_url", "open"),
        RequestOneof::Camera(cam) => match cam.action() {
            crate::layout_proto::camera_params::Action::PickImage => ("camera", "pickImage"),
            crate::layout_proto::camera_params::Action::ScanQr => ("camera", "scanQrCode"),
            _ => ("camera", "takePhoto"),
        },
        RequestOneof::Location(_) => ("location", "getCurrentLocation"),
        RequestOneof::BiometricAuth(_) => ("biometrics", "authenticate"),
        RequestOneof::TimerSet(_) => ("timer", "setTimeout"),
        RequestOneof::TimerClear(_) => ("timer", "clearTimeout"),
        RequestOneof::HttpFetch(_) => ("http", "fetch"),
        RequestOneof::HttpAbort(_) => ("http", "abort"),
        RequestOneof::Clipboard(clip) => match clip.action() {
            crate::layout_proto::clipboard_params::Action::Read => ("clipboard", "readText"),
            _ => ("clipboard", "writeText"),
        },
        RequestOneof::Dialog(_) => ("dialog", "show"),
        RequestOneof::Haptic(_) => ("haptic", "trigger"),
        RequestOneof::Share(_) => ("share", "send"),
        RequestOneof::Focus(_) => ("focus", "request"),
        RequestOneof::FilePicker(_) => ("device", "showFilePicker"),
        RequestOneof::NodeMethod(nm) => match nm.method() {
            crate::layout_proto::node_method_request::Method::NodeMethodBlur => ("node", "blur"),
            crate::layout_proto::node_method_request::Method::NodeMethodClick => ("node", "click"),
            _ => ("node", "scrollIntoView"),
        },
        RequestOneof::SetLocale(_) => ("i18n", "setLocale"),
        RequestOneof::SseSubscribe(_) => ("sse", "subscribe"),
        RequestOneof::SseUnsubscribe(_) => ("sse", "unsubscribe"),
        RequestOneof::HostInvoke(_) => ("host", "invoke"),
        RequestOneof::SecureStorageSet(_) => ("secureStorage", "set"),
        RequestOneof::SecureStorageHas(_) => ("secureStorage", "has"),
        RequestOneof::SecureStorageRemove(_) => ("secureStorage", "remove"),
        RequestOneof::BlobStat(_) => ("blobs", "stat"),
        RequestOneof::BlobRelease(_) => ("blobs", "release"),
        RequestOneof::BlobUrl(_) => ("blobs", "url"),
        RequestOneof::HostEventsSubscribe(_) => ("host", "eventsSubscribe"),
        _ => ("", ""),
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn screen_transition_from_token(token: &str) -> crate::layout_proto::ScreenTransition {
    match token.trim().to_ascii_lowercase().as_str() {
        "fade" => crate::layout_proto::ScreenTransition::Fade,
        "slide-left" | "slide_left" => crate::layout_proto::ScreenTransition::SlideLeft,
        "slide-right" | "slide_right" => crate::layout_proto::ScreenTransition::SlideRight,
        "zoom" => crate::layout_proto::ScreenTransition::Zoom,
        "none" => crate::layout_proto::ScreenTransition::None,
        _ => crate::layout_proto::ScreenTransition::Unspecified,
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn haptic_pattern_from_token(token: &str) -> crate::layout_proto::HapticPattern {
    match token.trim().to_ascii_lowercase().as_str() {
        "selection" => crate::layout_proto::HapticPattern::Selection,
        "light" => crate::layout_proto::HapticPattern::ImpactLight,
        "medium" | "impact" | "" => crate::layout_proto::HapticPattern::ImpactMedium,
        "heavy" => crate::layout_proto::HapticPattern::ImpactHeavy,
        "success" => crate::layout_proto::HapticPattern::NotificationSuccess,
        "warning" => crate::layout_proto::HapticPattern::NotificationWarning,
        "error" => crate::layout_proto::HapticPattern::NotificationError,
        "custom" => crate::layout_proto::HapticPattern::Custom,
        _ => crate::layout_proto::HapticPattern::ImpactMedium,
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn obj_string(
    obj: Option<&JsObject>,
    key: &str,
    context: &mut Context,
) -> JsResult<Option<String>> {
    let Some(obj) = obj else { return Ok(None) };
    let val = obj.get(JsString::from(key), context)?;
    if val.is_null_or_undefined() {
        return Ok(None);
    }
    let s = val.to_string(context)?.to_std_string_escaped();
    check_value_size("native_enqueue_plugin", &s)?;
    Ok(Some(s))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn obj_bool(
    obj: Option<&JsObject>,
    key: &str,
    context: &mut Context,
) -> JsResult<Option<bool>> {
    let Some(obj) = obj else { return Ok(None) };
    let val = obj.get(JsString::from(key), context)?;
    if val.is_null_or_undefined() {
        return Ok(None);
    }
    Ok(Some(val.to_boolean()))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn obj_f64(
    obj: Option<&JsObject>,
    key: &str,
    context: &mut Context,
) -> JsResult<Option<f64>> {
    let Some(obj) = obj else { return Ok(None) };
    let val = obj.get(JsString::from(key), context)?;
    if val.is_null_or_undefined() {
        return Ok(None);
    }
    let n = val.to_number(context)?;
    Ok(if n.is_finite() { Some(n) } else { None })
}

#[cfg(feature = "boa_scripting")]
const MAX_SHARE_FILES_TRUSTED: usize = 16;
#[cfg(feature = "boa_scripting")]
const MAX_SHARE_FILES_UNTRUSTED: usize = 4;
#[cfg(feature = "boa_scripting")]
const MAX_SHARE_BYTES_TRUSTED: usize = 8 * 1024 * 1024;
#[cfg(feature = "boa_scripting")]
const MAX_SHARE_BYTES_UNTRUSTED: usize = 4 * 1024 * 1024;

#[cfg(feature = "boa_scripting")]
fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Decodes a `data:` URL or raw base64 string into `(bytes, inferred_mime)`.
#[cfg(feature = "boa_scripting")]
fn decode_share_data_string(raw: &str, max_bytes: usize) -> JsResult<(Vec<u8>, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok((Vec::new(), None));
    }
    if trimmed.len() > max_bytes.saturating_mul(2).saturating_add(256) {
        return Err(JsNativeError::range()
            .with_message(format!("share file data exceeds maximum size of {max_bytes} bytes"))
            .into());
    }
    let (inferred_mime, decoded) = if trimmed.as_bytes().len() >= 5
        && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"data:")
    {
        let Some(comma) = trimmed.find(',') else {
            return Err(JsNativeError::typ()
                .with_message("share file data URL is missing ',' separator")
                .into());
        };
        let meta = &trimmed[5..comma];
        let payload = &trimmed[comma + 1..];
        let mut is_base64 = false;
        let mut mime: Option<String> = None;
        for (idx, part) in meta.split(';').enumerate() {
            let p = part.trim();
            if idx == 0 && !p.is_empty() && p.contains('/') {
                mime = Some(p.to_string());
            } else if p.eq_ignore_ascii_case("base64") {
                is_base64 = true;
            }
        }
        let bytes = if is_base64 {
            crate::entity_arena::base64_decode(payload).map_err(|e| {
                JsNativeError::typ().with_message(format!("invalid share file base64: {e}"))
            })?
        } else {
            percent_decode_bytes(payload)
        };
        (mime, bytes)
    } else {
        let bytes = crate::entity_arena::base64_decode(trimmed).map_err(|e| {
            JsNativeError::typ().with_message(format!("invalid share file base64: {e}"))
        })?;
        (None, bytes)
    };
    if decoded.len() > max_bytes {
        return Err(JsNativeError::range()
            .with_message(format!("share file data exceeds maximum size of {max_bytes} bytes"))
            .into());
    }
    Ok((decoded, inferred_mime))
}

/// Extracts binary bytes from a JS `Uint8Array` / `TypedArray` / `ArrayBuffer` or base64/`data:` string.
#[cfg(feature = "boa_scripting")]
fn extract_share_file_data(
    val: &JsValue,
    max_bytes: usize,
    context: &mut Context,
) -> JsResult<(Vec<u8>, Option<String>)> {
    if val.is_null_or_undefined() {
        return Ok((Vec::new(), None));
    }
    if let Some(obj) = val.as_object() {
        if let Ok(ta) = boa_engine::object::builtins::JsTypedArray::from_object(obj.clone()) {
            let (Ok(buf_val), Ok(offset), Ok(len)) =
                (ta.buffer(context), ta.byte_offset(context), ta.byte_length(context))
            else {
                return Ok((Vec::new(), None));
            };
            if len > max_bytes {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "share file data exceeds maximum size of {max_bytes} bytes"
                    ))
                    .into());
            }
            if let Some(ab) = buf_val
                .as_object()
                .and_then(|o| boa_engine::object::builtins::JsArrayBuffer::from_object(o).ok())
            {
                if let Some(slice) = ab.data() {
                    let end = offset.saturating_add(len).min(slice.len());
                    return Ok((slice[offset.min(end)..end].to_vec(), None));
                }
            }
            return Ok((Vec::new(), None));
        }
        if let Ok(ab) = boa_engine::object::builtins::JsArrayBuffer::from_object(obj.clone()) {
            if let Some(slice) = ab.data() {
                if slice.len() > max_bytes {
                    return Err(JsNativeError::range()
                        .with_message(format!(
                            "share file data exceeds maximum size of {max_bytes} bytes"
                        ))
                        .into());
                }
                return Ok((slice.to_vec(), None));
            }
            return Ok((Vec::new(), None));
        }
    }
    let s = val.to_string(context)?.to_std_string_escaped();
    decode_share_data_string(&s, max_bytes)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn obj_string_vec(
    obj: Option<&JsObject>,
    key: &str,
    context: &mut Context,
) -> JsResult<Vec<String>> {
    let Some(obj) = obj else { return Ok(Vec::new()) };
    let val = obj.get(JsString::from(key), context)?;
    let Some(arr_obj) = val.as_object() else { return Ok(Vec::new()) };
    let len =
        arr_obj.get(JsString::from("length"), context)?.to_number(context).unwrap_or(0.0) as usize;
    let mut out = Vec::with_capacity(len.min(64));
    for i in 0..len.min(64) {
        let elem = arr_obj.get(i, context)?;
        if !elem.is_null_or_undefined() {
            let s = elem.to_string(context)?.to_std_string_escaped();
            check_value_size("native_enqueue_plugin", &s)?;
            out.push(s);
        }
    }
    Ok(out)
}

#[cfg(feature = "boa_scripting")]
fn is_valid_secure_storage_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= SECURITY_MAX_SECURE_STORAGE_KEY_BYTES
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(feature = "boa_scripting")]
fn is_printable_ascii(s: &str) -> bool {
    s.bytes().all(|b| (0x20..=0x7E).contains(&b))
}

#[cfg(feature = "boa_scripting")]
fn is_valid_blob_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 41 || !bytes.starts_with(b"blob_") {
        return false;
    }
    let u = &bytes[5..];
    for (i, &b) in u.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !matches!(b, b'0'..=b'9' | b'a'..=b'f') {
            return false;
        }
    }
    true
}

#[cfg(feature = "boa_scripting")]
fn is_valid_multipart_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= SECURITY_MAX_FETCH_MULTIPART_NAME_BYTES
        && s.bytes().all(|b| (0x20..=0x7E).contains(&b) && b != b'"' && b != b'\\')
}

#[cfg(feature = "boa_scripting")]
fn sanitize_blob_filename(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(SECURITY_MAX_BLOB_NAME_BYTES));
    let mut last_dot = false;
    for ch in raw.chars() {
        if ch <= '\x1F' || ch == '\x7F' || ch == '/' || ch == '\\' || ch == '"' || ch == '\0' {
            last_dot = false;
            continue;
        }
        if ch == '.' && last_dot {
            continue;
        }
        if cleaned.len() + ch.len_utf8() > SECURITY_MAX_BLOB_NAME_BYTES {
            break;
        }
        cleaned.push(ch);
        last_dot = ch == '.';
    }
    cleaned.trim_matches('.').trim().to_string()
}

#[cfg(feature = "boa_scripting")]
fn count_substitution_occurrences(template: &[u8], keys: &[&[u8]]) -> usize {
    if template.is_empty() || keys.is_empty() {
        return 0;
    }
    let mut sorted: Vec<&[u8]> = keys.to_vec();
    sorted.sort_by(|a, b| b.len().cmp(&a.len()));
    let mut pos = 0usize;
    let mut count = 0usize;
    while pos < template.len() {
        let rest = &template[pos..];
        if let Some(k) = sorted.iter().find(|k| rest.starts_with(k)) {
            count += 1;
            if count > SECURITY_MAX_FETCH_BLOB_SUB_OCCURRENCES {
                return count;
            }
            pos += k.len();
        } else {
            pos += 1;
        }
    }
    count
}

/// Validates and normalizes an exact hostname for `secureStorage.set(..., { allowedHosts })`.
/// Rejects wildcards, whitespace, schemes, paths, ports, userinfo, queries, fragments, and
/// leading/trailing/empty labels. Accepts `::1` and `[::1]` (normalized to `::1`).
#[cfg(feature = "boa_scripting")]
fn normalize_allowed_host(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > SECURITY_MAX_SECURE_STORAGE_HOST_BYTES {
        return None;
    }
    if raw.bytes().any(|b| {
        b <= 0x20 || b >= 0x7f || matches!(b, b'*' | b'/' | b'\\' | b'?' | b'#' | b'@' | b';' | b',' | b'%')
    }) {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with('[') || lower.ends_with(']') {
        if !(lower.starts_with('[') && lower.ends_with(']')) {
            return None;
        }
        let inner = &lower[1..lower.len() - 1];
        return if inner == "::1" { Some("::1".to_string()) } else { None };
    }
    if lower == "::1" {
        return Some("::1".to_string());
    }
    if lower.contains(':') || lower.contains('[') || lower.contains(']') {
        return None;
    }
    if lower.starts_with('.') || lower.ends_with('.') || lower.contains("..") {
        return None;
    }
    if !lower.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
        return None;
    }
    Some(lower)
}

#[cfg(feature = "boa_scripting")]
fn is_valid_rfc9110_token(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= SECURITY_MAX_FETCH_SECRET_HEADER_NAME_BYTES
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

#[cfg(feature = "boa_scripting")]
fn is_forbidden_secret_header_name(lower: &str) -> bool {
    matches!(
        lower,
        "cookie"
            | "host"
            | "origin"
            | "referer"
            | "set-cookie"
            | "set-cookie2"
            | "connection"
            | "content-length"
            | "transfer-encoding"
            | "keep-alive"
            | "te"
            | "trailer"
            | "upgrade"
            | "expect"
    ) || lower.starts_with("proxy-")
        || lower.starts_with("sec-")
}

#[cfg(feature = "boa_scripting")]
fn read_bounded_js_string(
    val: &JsValue,
    max_bytes: usize,
    context: &mut Context,
) -> JsResult<Result<String, ()>> {
    if let Some(s) = val.as_string() {
        if s.len() > max_bytes {
            return Ok(Err(()));
        }
        let out = s.to_std_string_escaped();
        if out.len() > max_bytes {
            return Ok(Err(()));
        }
        return Ok(Ok(out));
    }
    let js_s = val.to_string(context)?;
    if js_s.len() > max_bytes {
        return Ok(Err(()));
    }
    let out = js_s.to_std_string_escaped();
    if out.len() > max_bytes {
        return Ok(Err(()));
    }
    Ok(Ok(out))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn build_plugin_call(
    plugin: &str,
    method: &str,
    callback_id: &str,
    params_obj: Option<&JsObject>,
    is_trusted: bool,
    is_mcp_guest: bool,
    context: &mut Context,
) -> JsResult<Option<(PluginCall, u64)>> {
    let mut call = PluginCall::new();
    call.set_callback_id(callback_id);
    let mut extra_bytes: usize = 0;

    match (plugin, method) {
        ("router", "push") => {
            let path = obj_string(params_obj, "path", context)?.unwrap_or_default();
            let transition_str = obj_string(params_obj, "transition", context)?.unwrap_or_default();
            extra_bytes += path.len() + transition_str.len();
            let mut req = crate::layout_proto::RouterPushRequest::new();
            req.set_path(path);
            req.set_transition(screen_transition_from_token(&transition_str));
            call.set_router_push(req);
        }
        ("router", "replace") => {
            let path = obj_string(params_obj, "path", context)?.unwrap_or_default();
            let transition_str = obj_string(params_obj, "transition", context)?.unwrap_or_default();
            extra_bytes += path.len() + transition_str.len();
            let mut req = crate::layout_proto::RouterReplaceRequest::new();
            req.set_path(path);
            req.set_transition(screen_transition_from_token(&transition_str));
            call.set_router_replace(req);
        }
        ("router", "updateLocation") => {
            if let Some(obj) = params_obj {
                let pval = obj.get(JsString::from("pathname"), context)?;
                if !pval.is_undefined() {
                    return Err(JsNativeError::typ()
                        .with_message("SecurityError: same-route location update cannot change pathname")
                        .into());
                }
            }
            let search = obj_string(params_obj, "search", context)?.unwrap_or_default();
            let hash = obj_string(params_obj, "hash", context)?.unwrap_or_default();
            let raw_state = obj_string(params_obj, "stateJson", context)?.unwrap_or_default();
            let state_json = if raw_state.is_empty() { "null".to_string() } else { raw_state };
            let has_title = obj_bool(params_obj, "hasTitle", context)?.unwrap_or(false);
            let title = if has_title {
                obj_string(params_obj, "title", context)?.unwrap_or_default()
            } else {
                String::new()
            };
            let replace = obj_bool(params_obj, "replace", context)?.unwrap_or(false);
            if (!search.is_empty() && !search.starts_with('?'))
                || (!hash.is_empty() && !hash.starts_with('#'))
            {
                return Err(JsNativeError::typ()
                    .with_message("Invalid search or hash in router.updateLocation")
                    .into());
            }
            if search.len() > SECURITY_MAX_LOCATION_SEARCH_BYTES {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "Location search exceeds maximum size ({SECURITY_MAX_LOCATION_SEARCH_BYTES} bytes)"
                    ))
                    .into());
            }
            if hash.len() > SECURITY_MAX_LOCATION_HASH_BYTES {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "Location hash exceeds maximum size ({SECURITY_MAX_LOCATION_HASH_BYTES} bytes)"
                    ))
                    .into());
            }
            if state_json.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "Location state exceeds maximum size ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                    ))
                    .into());
            }
            if serde_json::from_str::<serde_json::Value>(&state_json).is_err() {
                return Err(JsNativeError::typ()
                    .with_message("Location stateJson must be valid JSON")
                    .into());
            }
            if title.len() > SECURITY_MAX_LOCATION_TITLE_BYTES {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "Location title exceeds maximum size ({SECURITY_MAX_LOCATION_TITLE_BYTES} bytes)"
                    ))
                    .into());
            }
            extra_bytes += search.len() + hash.len() + state_json.len() + title.len();
            let mut req = crate::layout_proto::RouterUpdateLocationRequest::new();
            req.set_search(search);
            req.set_hash(hash);
            req.set_state_json(state_json);
            req.set_update_title(has_title);
            req.set_title(title);
            req.set_replace(replace);
            call.set_router_update_location(req);
        }
        ("router", "locationSubscribe") => {
            let subscription_id =
                obj_string(params_obj, "subscriptionId", context)?.unwrap_or_default();
            if subscription_id.is_empty()
                || subscription_id.len() > SECURITY_MAX_LOCATION_SUBSCRIPTION_ID_BYTES
                || !callback_id.starts_with("rloc_")
            {
                return Ok(None);
            }
            extra_bytes += subscription_id.len();
            let mut req = crate::layout_proto::RouterLocationSubscribeRequest::new();
            req.set_subscription_id(subscription_id);
            call.set_router_location_subscribe(req);
        }
        ("host", "eventsSubscribe") => {
            if !is_trusted || is_mcp_guest || !callback_id.starts_with("hev_") {
                return Ok(None);
            }
            call.set_host_events_subscribe(crate::layout_proto::HostEventsSubscribeRequest::new());
        }
        ("router", "locationUnsubscribe") => {
            let subscription_id =
                obj_string(params_obj, "subscriptionId", context)?.unwrap_or_default();
            if subscription_id.is_empty()
                || subscription_id.len() > SECURITY_MAX_LOCATION_SUBSCRIPTION_ID_BYTES
            {
                return Ok(None);
            }
            extra_bytes += subscription_id.len();
            let mut req = crate::layout_proto::RouterLocationUnsubscribeRequest::new();
            req.set_subscription_id(subscription_id);
            call.set_router_location_unsubscribe(req);
        }
        ("router", "pop") => {
            call.set_router_pop(crate::layout_proto::RouterPopRequest::new());
        }
        ("router", "reload") => {
            call.set_router_reload(crate::layout_proto::RouterReloadRequest::new());
        }
        ("system", "refresh") => {
            call.set_system_refresh(crate::layout_proto::SystemRefreshRequest::new());
        }
        ("open_url", "open") => {
            let url = obj_string(params_obj, "url", context)?.unwrap_or_default();
            extra_bytes += url.len();
            let mut req = crate::layout_proto::OpenUrlRequest::new();
            req.set_url(url);
            call.set_open_url(req);
        }
        ("camera", "takePhoto" | "capturePhoto" | "pickImage" | "scanQrCode") => {
            let mut cam = crate::layout_proto::CameraParams::new();
            let action = match method {
                "pickImage" => crate::layout_proto::camera_params::Action::PickImage,
                "scanQrCode" => crate::layout_proto::camera_params::Action::ScanQr,
                _ => crate::layout_proto::camera_params::Action::CapturePhoto,
            };
            cam.set_action(action);
            call.set_camera(cam);
        }
        ("location", "getCurrentLocation") => {
            call.set_location(crate::layout_proto::LocationRequest::new());
        }
        ("biometrics", "authenticate") => {
            let reason = obj_string(params_obj, "reason", context)?.unwrap_or_default();
            extra_bytes += reason.len();
            let mut req = crate::layout_proto::BiometricAuthRequest::new();
            req.set_reason(reason);
            call.set_biometric_auth(req);
        }
        ("timer", "setTimeout") => {
            let raw_ms = obj_f64(params_obj, "delayMs", context)?.unwrap_or(0.0);
            let clamped_ms = if raw_ms.is_finite() && raw_ms > 0.0 { raw_ms as i64 } else { 0 };
            let floor_ms = if is_trusted {
                0
            } else {
                aether_common::constants::SECURITY_MIN_DELAY_MS_UNTRUSTED as i64
            };
            let mut req = crate::layout_proto::TimerSetRequest::new();
            req.set_delay_ms(clamped_ms.max(floor_ms));
            call.set_timer_set(req);
        }
        ("timer", "clearTimeout") => {
            let timer_id = obj_string(params_obj, "timerId", context)?.unwrap_or_default();
            extra_bytes += timer_id.len();
            let mut req = crate::layout_proto::TimerClearRequest::new();
            req.set_timer_id(timer_id);
            call.set_timer_clear(req);
        }
        ("http", "fetch") => {
            let url = obj_string(params_obj, "url", context)?.unwrap_or_default();
            let options_val = match params_obj {
                Some(obj) => Some(obj.get(JsString::from("options"), context)?),
                None => None,
            };
            let options_obj = options_val.as_ref().and_then(|v| v.as_object());
            let method_str = match obj_string(options_obj.as_ref(), "method", context)? {
                Some(m) if !m.is_empty() => m,
                _ => obj_string(params_obj, "method", context)?
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "GET".to_string()),
            };
            let body = match obj_string(options_obj.as_ref(), "body", context)? {
                Some(b) => b,
                None => obj_string(params_obj, "body", context)?.unwrap_or_default(),
            };
            let read_u32_opt = |key: &str, max_val: u32, ctx: &mut Context| -> JsResult<u32> {
                let raw = match options_obj.as_ref() {
                    Some(opt) => {
                        let v = opt.get(JsString::from(key), ctx)?;
                        if !v.is_null_or_undefined() {
                            Some(v)
                        } else {
                            None
                        }
                    }
                    None => None,
                };
                let raw = match (raw, params_obj) {
                    (Some(v), _) => Some(v),
                    (None, Some(p)) => {
                        let v = p.get(JsString::from(key), ctx)?;
                        if !v.is_null_or_undefined() {
                            Some(v)
                        } else {
                            None
                        }
                    }
                    (None, None) => None,
                };
                let Some(val) = raw else { return Ok(0) };
                let n = val.to_number(ctx)?;
                if !n.is_finite() || n <= 0.0 {
                    return Ok(0);
                }
                Ok(n.floor().clamp(1.0, max_val as f64) as u32)
            };
            if callback_id.starts_with("sse_") || callback_id.starts_with("rloc_") {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: fetch callbackId may not use reserved 'sse_' or 'rloc_' prefix",
                    context,
                );
                return Ok(None);
            }
            let raw_response_type = match obj_string(options_obj.as_ref(), "responseType", context)? {
                Some(r) if !r.is_empty() => r,
                _ => obj_string(params_obj, "responseType", context)?.unwrap_or_default(),
            };
            let response_type = raw_response_type.trim().to_ascii_lowercase();
            if !matches!(response_type.as_str(), "" | "text" | "blob") {
                reject_blocked_callback(
                    callback_id,
                    &format!("fetch: unsupported responseType '{raw_response_type}'"),
                    context,
                );
                return Ok(None);
            }
            let max_bytes_cap = if response_type == "blob" {
                SECURITY_MAX_BLOB_STORE_BYTES as u32
            } else {
                SECURITY_SCRIPT_MAX_VALUE_BYTES as u32
            };
            let timeout_ms =
                read_u32_opt("timeoutMs", SECURITY_SCRIPT_MAX_FETCH_TIMEOUT_MS, context)?;
            let max_bytes = read_u32_opt("maxBytes", max_bytes_cap, context)?;
            let request_id = match obj_string(options_obj.as_ref(), "requestId", context)? {
                Some(r) if !r.is_empty() => r,
                _ => obj_string(params_obj, "requestId", context)?.unwrap_or_default(),
            };
            if request_id.len() > SECURITY_MAX_FETCH_REQUEST_ID_BYTES {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "fetch: requestId exceeds maximum length of \
                         {SECURITY_MAX_FETCH_REQUEST_ID_BYTES} bytes"
                    ),
                    context,
                );
                return Ok(None);
            }
            let raw_cache = match obj_string(options_obj.as_ref(), "cache", context)? {
                Some(c) if !c.is_empty() => c,
                _ => obj_string(params_obj, "cache", context)?.unwrap_or_default(),
            };
            let cache_mode = raw_cache.trim().to_ascii_lowercase();
            if !matches!(cache_mode.as_str(), "" | "default" | "no-store" | "no-cache") {
                reject_blocked_callback(
                    callback_id,
                    &format!("fetch: unsupported cache mode '{raw_cache}'"),
                    context,
                );
                return Ok(None);
            }
            let method_upper = method_str.trim().to_ascii_uppercase();
            let body_is_empty = body.is_empty();
            let body_bytes_snapshot = body.clone();
            extra_bytes += url.len()
                + method_str.len()
                + body.len()
                + request_id.len()
                + cache_mode.len()
                + response_type.len();
            let mut req = crate::layout_proto::HttpFetchRequest::new();
            req.set_url(url);
            req.set_method(method_str);
            req.set_body(body);
            req.set_timeout_ms(timeout_ms);
            req.set_max_bytes(max_bytes);
            req.set_request_id(request_id);
            req.set_cache_mode(cache_mode);
            if !response_type.is_empty() {
                req.set_response_type(response_type.as_str());
            }
            let body_blob_id = match obj_string(options_obj.as_ref(), "bodyBlobId", context)? {
                Some(b) if !b.is_empty() => b,
                _ => obj_string(params_obj, "bodyBlobId", context)?.unwrap_or_default(),
            };
            let get_opt_or_param = |key: &str, ctx: &mut Context| -> JsResult<JsValue> {
                if let Some(opt) = options_obj.as_ref() {
                    let v = opt.get(JsString::from(key), ctx)?;
                    if !v.is_null_or_undefined() {
                        return Ok(v);
                    }
                }
                if let Some(p) = params_obj {
                    let v = p.get(JsString::from(key), ctx)?;
                    if !v.is_null_or_undefined() {
                        return Ok(v);
                    }
                }
                Ok(JsValue::undefined())
            };
            let multipart_val = get_opt_or_param("bodyMultipart", context)?;
            let subs_val = get_opt_or_param("bodyBlobSubstitutions", context)?;
            let has_blob_body = !body_blob_id.is_empty();
            let has_multipart = !multipart_val.is_null_or_undefined()
                && !multipart_val.as_object().is_some_and(|o| {
                    o.is_array()
                        && o.get(JsString::from("length"), context)
                            .ok()
                            .and_then(|l| l.to_number(context).ok())
                            .is_some_and(|n| n == 0.0)
                });
            let has_subs = !subs_val.is_null_or_undefined();
            if (response_type == "blob" || has_blob_body || has_multipart || has_subs)
                && (!is_trusted || is_mcp_guest)
            {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: blob fetch options are only allowed on trusted routes",
                    context,
                );
                return Ok(None);
            }
            if has_subs && body_is_empty {
                reject_blocked_callback(
                    callback_id,
                    "fetch: bodyBlobSubstitutions requires a non-empty body template",
                    context,
                );
                return Ok(None);
            }
            let body_modes = usize::from(!body_is_empty || has_subs)
                + usize::from(has_blob_body)
                + usize::from(has_multipart);
            if body_modes > 1 {
                reject_blocked_callback(
                    callback_id,
                    "fetch: body, bodyBlobId, bodyMultipart, and bodyBlobSubstitutions are \
                     mutually exclusive (except body with bodyBlobSubstitutions)",
                    context,
                );
                return Ok(None);
            }
            if (has_blob_body || has_multipart || has_subs)
                && matches!(method_upper.as_str(), "GET" | "HEAD")
            {
                reject_blocked_callback(
                    callback_id,
                    "fetch: GET/HEAD requests may not include a blob body",
                    context,
                );
                return Ok(None);
            }
            if has_blob_body {
                if !is_valid_blob_id(&body_blob_id) {
                    reject_blocked_callback(callback_id, "fetch: bodyBlobId is invalid", context);
                    return Ok(None);
                }
                extra_bytes += body_blob_id.len();
                req.set_body_blob_id(body_blob_id);
            }
            if has_multipart {
                let Some(arr) = multipart_val.as_object().filter(|o| o.is_array()) else {
                    reject_blocked_callback(
                        callback_id,
                        "fetch: bodyMultipart must be an array",
                        context,
                    );
                    return Ok(None);
                };
                let len_f = arr
                    .get(JsString::from("length"), context)?
                    .to_number(context)
                    .unwrap_or(0.0);
                let len = if len_f.is_finite() && len_f > 0.0 { len_f as usize } else { 0 };
                if len > SECURITY_MAX_FETCH_MULTIPART_PARTS {
                    reject_blocked_callback(
                        callback_id,
                        &format!(
                            "fetch: bodyMultipart exceeds maximum of \
                             {SECURITY_MAX_FETCH_MULTIPART_PARTS} parts"
                        ),
                        context,
                    );
                    return Ok(None);
                }
                let mut total_inline_bytes: usize = 0;
                for i in 0..len {
                    let item = arr.get(i, context)?;
                    let Some(item_obj) = item.as_object() else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: each bodyMultipart entry must be an object",
                            context,
                        );
                        return Ok(None);
                    };
                    let name_val = item_obj.get(JsString::from("name"), context)?;
                    let Some(name_js) = name_val.as_string() else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyMultipart part name must be a string",
                            context,
                        );
                        return Ok(None);
                    };
                    let Ok(name) = read_bounded_js_string(
                        &JsValue::from(name_js.clone()),
                        SECURITY_MAX_FETCH_MULTIPART_NAME_BYTES,
                        context,
                    )? else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyMultipart part name exceeds maximum length",
                            context,
                        );
                        return Ok(None);
                    };
                    if !is_valid_multipart_name(&name) {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyMultipart part name is invalid",
                            context,
                        );
                        return Ok(None);
                    }
                    let val_raw = item_obj.get(JsString::from("value"), context)?;
                    let blob_raw = item_obj.get(JsString::from("blobId"), context)?;
                    let has_val = !val_raw.is_null_or_undefined();
                    let has_pblob = !blob_raw.is_null_or_undefined();
                    if has_val && has_pblob {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyMultipart part cannot specify both value and blobId",
                            context,
                        );
                        return Ok(None);
                    }
                    let mut mp = crate::layout_proto::MultipartPart::new();
                    mp.set_name(name.as_str());
                    extra_bytes += name.len();
                    if has_pblob {
                        let Some(b_js) = blob_raw.as_string() else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart blobId must be a string",
                                context,
                            );
                            return Ok(None);
                        };
                        let Ok(bid) =
                            read_bounded_js_string(&JsValue::from(b_js.clone()), 64, context)?
                        else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart blobId is invalid",
                                context,
                            );
                            return Ok(None);
                        };
                        if !is_valid_blob_id(&bid) {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart blobId is invalid",
                                context,
                            );
                            return Ok(None);
                        }
                        extra_bytes += bid.len();
                        mp.set_blob_id(bid);
                        let fn_raw = item_obj.get(JsString::from("filename"), context)?;
                        if !fn_raw.is_null_or_undefined() {
                            let Some(fn_js) = fn_raw.as_string() else {
                                reject_blocked_callback(
                                    callback_id,
                                    "fetch: bodyMultipart filename must be a string",
                                    context,
                                );
                                return Ok(None);
                            };
                            let Ok(raw_fn) = read_bounded_js_string(
                                &JsValue::from(fn_js.clone()),
                                SECURITY_MAX_BLOB_NAME_BYTES * 4,
                                context,
                            )? else {
                                reject_blocked_callback(
                                    callback_id,
                                    "fetch: bodyMultipart filename exceeds maximum length",
                                    context,
                                );
                                return Ok(None);
                            };
                            let clean_fn = sanitize_blob_filename(&raw_fn);
                            extra_bytes += clean_fn.len();
                            mp.set_filename(clean_fn);
                        }
                    } else if has_val {
                        let Some(v_js) = val_raw.as_string() else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart value must be a string",
                                context,
                            );
                            return Ok(None);
                        };
                        let Ok(v_str) = read_bounded_js_string(
                            &JsValue::from(v_js.clone()),
                            SECURITY_SCRIPT_MAX_VALUE_BYTES,
                            context,
                        )? else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart value exceeds maximum size",
                                context,
                            );
                            return Ok(None);
                        };
                        total_inline_bytes = total_inline_bytes.saturating_add(v_str.len());
                        if total_inline_bytes > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: bodyMultipart inline values exceed maximum size",
                                context,
                            );
                            return Ok(None);
                        }
                        extra_bytes += v_str.len();
                        mp.set_value(v_str);
                    }
                    req.body_multipart_mut().push(mp);
                }
            }
            if has_subs {
                let Some(sub_obj) = subs_val.as_object().filter(|o| !o.is_array()) else {
                    reject_blocked_callback(
                        callback_id,
                        "fetch: bodyBlobSubstitutions must be an object",
                        context,
                    );
                    return Ok(None);
                };
                let keys = sub_obj.own_property_keys(context)?;
                if keys.len() > SECURITY_MAX_FETCH_BLOB_SUBSTITUTIONS {
                    reject_blocked_callback(
                        callback_id,
                        &format!(
                            "fetch: bodyBlobSubstitutions exceeds maximum of \
                             {SECURITY_MAX_FETCH_BLOB_SUBSTITUTIONS} entries"
                        ),
                        context,
                    );
                    return Ok(None);
                }
                let mut key_strings: Vec<String> = Vec::with_capacity(keys.len());
                for k in keys {
                    let k_str = k.to_string();
                    if k_str.is_empty()
                        || k_str.len() > SECURITY_MAX_FETCH_BLOB_SUB_KEY_BYTES
                        || !is_printable_ascii(&k_str)
                    {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions placeholder key must be 1..128 \
                             printable ASCII characters",
                            context,
                        );
                        return Ok(None);
                    }
                    let entry_val = sub_obj.get(k, context)?;
                    let Some(entry_obj) = entry_val.as_object() else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: each bodyBlobSubstitutions entry must be an object",
                            context,
                        );
                        return Ok(None);
                    };
                    let b_raw = entry_obj.get(JsString::from("blobId"), context)?;
                    let Some(b_js) = b_raw.as_string() else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions blobId must be a string",
                            context,
                        );
                        return Ok(None);
                    };
                    let Ok(bid) =
                        read_bounded_js_string(&JsValue::from(b_js.clone()), 64, context)?
                    else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions blobId is invalid",
                            context,
                        );
                        return Ok(None);
                    };
                    if !is_valid_blob_id(&bid) {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions blobId is invalid",
                            context,
                        );
                        return Ok(None);
                    }
                    let enc_raw = entry_obj.get(JsString::from("encoding"), context)?;
                    let Some(enc_js) = enc_raw.as_string() else {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'",
                            context,
                        );
                        return Ok(None);
                    };
                    let enc = enc_js.to_std_string_escaped();
                    if !matches!(enc.as_str(), "base64" | "utf8") {
                        reject_blocked_callback(
                            callback_id,
                            "fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'",
                            context,
                        );
                        return Ok(None);
                    }
                    extra_bytes += k_str.len() + bid.len() + enc.len();
                    let mut bs = crate::layout_proto::BlobSubstitution::new();
                    bs.set_placeholder(k_str.as_str());
                    bs.set_blob_id(bid);
                    bs.set_encoding(enc);
                    req.body_blob_substitutions_mut().push(bs);
                    key_strings.push(k_str);
                }
                let key_slices: Vec<&[u8]> = key_strings.iter().map(|s| s.as_bytes()).collect();
                if count_substitution_occurrences(body_bytes_snapshot.as_bytes(), &key_slices)
                    > SECURITY_MAX_FETCH_BLOB_SUB_OCCURRENCES
                {
                    reject_blocked_callback(
                        callback_id,
                        &format!(
                            "fetch: bodyBlobSubstitutions exceeds maximum of \
                             {SECURITY_MAX_FETCH_BLOB_SUB_OCCURRENCES} occurrences"
                        ),
                        context,
                    );
                    return Ok(None);
                }
            }
            let secret_headers_val = {
                let from_opt = match options_obj.as_ref() {
                    Some(opt) => {
                        let v = opt.get(JsString::from("secretHeaders"), context)?;
                        if v.is_null_or_undefined() { None } else { Some(v) }
                    }
                    None => None,
                };
                match from_opt {
                    Some(v) => v,
                    None => match params_obj {
                        Some(p) => p.get(JsString::from("secretHeaders"), context)?,
                        None => JsValue::undefined(),
                    },
                }
            };
            let mut secret_header_names_lower: Vec<String> = Vec::new();
            if !secret_headers_val.is_null_or_undefined() {
                let Some(arr) = secret_headers_val.as_object().filter(|o| o.is_array()) else {
                    reject_blocked_callback(
                        callback_id,
                        "fetch: secretHeaders must be an array",
                        context,
                    );
                    return Ok(None);
                };
                let len_f = arr
                    .get(JsString::from("length"), context)?
                    .to_number(context)
                    .unwrap_or(0.0);
                let len = if len_f.is_finite() && len_f > 0.0 { len_f as usize } else { 0 };
                if len > 0 {
                    if !is_trusted || is_mcp_guest {
                        reject_blocked_callback(
                            callback_id,
                            "SecurityError: secretHeaders are only allowed on trusted routes",
                            context,
                        );
                        return Ok(None);
                    }
                    if len > SECURITY_MAX_FETCH_SECRET_HEADERS {
                        reject_blocked_callback(
                            callback_id,
                            &format!(
                                "fetch: secretHeaders exceeds maximum of \
                                 {SECURITY_MAX_FETCH_SECRET_HEADERS} entries"
                            ),
                            context,
                        );
                        return Ok(None);
                    }
                    for i in 0..len {
                        let item = arr.get(i, context)?;
                        let Some(item_obj) = item.as_object() else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: each secretHeaders entry must be an object",
                                context,
                            );
                            return Ok(None);
                        };
                        let hn_val = item_obj.get(JsString::from("headerName"), context)?;
                        let Some(hn_str) = hn_val.as_string() else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders entry headerName must be a string",
                                context,
                            );
                            return Ok(None);
                        };
                        let Ok(header_name) = read_bounded_js_string(
                            &JsValue::from(hn_str.clone()),
                            SECURITY_MAX_FETCH_SECRET_HEADER_NAME_BYTES,
                            context,
                        )? else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders headerName is too long",
                                context,
                            );
                            return Ok(None);
                        };
                        if !is_valid_rfc9110_token(&header_name) {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders headerName is not a valid HTTP header token",
                                context,
                            );
                            return Ok(None);
                        }
                        let lower = header_name.to_ascii_lowercase();
                        if is_forbidden_secret_header_name(&lower) {
                            reject_blocked_callback(
                                callback_id,
                                &format!(
                                    "SecurityError: header '{header_name}' may not be set via \
                                     secretHeaders"
                                ),
                                context,
                            );
                            return Ok(None);
                        }
                        if secret_header_names_lower.iter().any(|existing| existing == &lower) {
                            reject_blocked_callback(
                                callback_id,
                                &format!("fetch: duplicate secretHeaders entry '{header_name}'"),
                                context,
                            );
                            return Ok(None);
                        }
                        let sk_val = item_obj.get(JsString::from("secretKey"), context)?;
                        let Some(sk_str) = sk_val.as_string() else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders entry secretKey must be a string",
                                context,
                            );
                            return Ok(None);
                        };
                        let Ok(secret_key) = read_bounded_js_string(
                            &JsValue::from(sk_str.clone()),
                            SECURITY_MAX_SECURE_STORAGE_KEY_BYTES,
                            context,
                        )? else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders secretKey is invalid",
                                context,
                            );
                            return Ok(None);
                        };
                        if !is_valid_secure_storage_key(&secret_key) {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders secretKey is invalid",
                                context,
                            );
                            return Ok(None);
                        }
                        let pfx_val = item_obj.get(JsString::from("prefix"), context)?;
                        let prefix = if pfx_val.is_null_or_undefined() {
                            String::new()
                        } else if let Some(pfx_str) = pfx_val.as_string() {
                            let Ok(p) = read_bounded_js_string(
                                &JsValue::from(pfx_str.clone()),
                                SECURITY_MAX_FETCH_SECRET_HEADER_PREFIX_BYTES,
                                context,
                            )? else {
                                reject_blocked_callback(
                                    callback_id,
                                    "fetch: secretHeaders prefix exceeds maximum length",
                                    context,
                                );
                                return Ok(None);
                            };
                            if !is_printable_ascii(&p) {
                                reject_blocked_callback(
                                    callback_id,
                                    "fetch: secretHeaders prefix must contain only printable ASCII \
                                     characters (0x20-0x7E)",
                                    context,
                                );
                                return Ok(None);
                            }
                            p
                        } else {
                            reject_blocked_callback(
                                callback_id,
                                "fetch: secretHeaders prefix must be a string",
                                context,
                            );
                            return Ok(None);
                        };
                        extra_bytes += header_name.len() + secret_key.len() + prefix.len();
                        let mut sh = crate::layout_proto::SecretHeaderRef::new();
                        sh.set_header_name(header_name);
                        sh.set_secret_key(secret_key);
                        sh.set_prefix(prefix);
                        req.secret_headers_mut().push(sh);
                        secret_header_names_lower.push(lower);
                    }
                }
            }
            let headers_val = match options_obj {
                Some(opt) => Some(opt.get(JsString::from("headers"), context)?),
                None => match params_obj {
                    Some(p) => Some(p.get(JsString::from("headers"), context)?),
                    None => None,
                },
            };
            if let Some(hdr_obj) = headers_val.as_ref().and_then(|v| v.as_object()) {
                for key in hdr_obj.own_property_keys(context)? {
                    let k_str = key.to_string();
                    let k_lower = k_str.trim().to_ascii_lowercase();
                    if secret_header_names_lower.iter().any(|sh| sh == &k_lower) {
                        continue;
                    }
                    let val = hdr_obj.get(key, context)?;
                    if !val.is_null_or_undefined() {
                        let v_str = val.to_string(context)?.to_std_string_escaped();
                        check_value_size("native_enqueue_plugin", &v_str)?;
                        extra_bytes += k_str.len() + v_str.len();
                        req.headers_mut().insert(k_str.as_str(), v_str.as_str());
                    }
                }
            }
            call.set_http_fetch(req);
        }
        ("http", "abort") => {
            let request_id = obj_string(params_obj, "requestId", context)?.unwrap_or_default();
            if request_id.is_empty() || request_id.len() > SECURITY_MAX_FETCH_REQUEST_ID_BYTES {
                return Ok(None);
            }
            extra_bytes += request_id.len();
            let mut req = crate::layout_proto::HttpAbortRequest::new();
            req.set_request_id(request_id);
            call.set_http_abort(req);
        }
        ("clipboard", "readText") => {
            let target_state_key =
                obj_string(params_obj, "targetStateKey", context)?.unwrap_or_default();
            let target_binding =
                obj_string(params_obj, "targetBinding", context)?.unwrap_or_default();
            extra_bytes += target_state_key.len() + target_binding.len();
            let mut req = crate::layout_proto::ClipboardParams::new();
            req.set_action(crate::layout_proto::clipboard_params::Action::Read);
            req.set_target_state_key(target_state_key);
            req.set_target_binding(target_binding);
            call.set_clipboard(req);
        }
        ("clipboard", "writeText") => {
            let text = obj_string(params_obj, "text", context)?.unwrap_or_default();
            extra_bytes += text.len();
            let mut req = crate::layout_proto::ClipboardParams::new();
            req.set_action(crate::layout_proto::clipboard_params::Action::Write);
            req.set_text(text);
            call.set_clipboard(req);
        }
        ("dialog", "show") => {
            let title =
                obj_string(params_obj, "title", context)?.unwrap_or_else(|| "Alert".to_string());
            let message = obj_string(params_obj, "message", context)?.unwrap_or_default();
            let target_node_id = match obj_string(params_obj, "targetNodeId", context)? {
                Some(id) if !id.is_empty() => id,
                _ => obj_string(params_obj, "targetId", context)?.unwrap_or_default(),
            };
            let open = obj_bool(params_obj, "open", context)?.unwrap_or(true);
            let modal = obj_bool(params_obj, "modal", context)?.unwrap_or(false);
            extra_bytes += title.len() + message.len() + target_node_id.len();
            let mut req = crate::layout_proto::DialogParams::new();
            req.set_title(title);
            req.set_message(message);
            req.set_target_node_id(target_node_id.clone());
            req.set_open(open);
            req.set_modal(modal);
            if !target_node_id.is_empty() {
                req.set_dialog_type(crate::layout_proto::dialog_params::DialogType::Custom);
            } else {
                req.set_dialog_type(crate::layout_proto::dialog_params::DialogType::Alert);
            }
            call.set_dialog(req);
        }
        ("haptic", "trigger") => {
            let type_str =
                obj_string(params_obj, "type", context)?.unwrap_or_else(|| "impact".to_string());
            let intensity = obj_f64(params_obj, "intensity", context)?.unwrap_or(0.0) as f32;
            let duration_ms = obj_f64(params_obj, "durationMs", context)?.unwrap_or(0.0) as i32;
            extra_bytes += type_str.len();
            let mut req = crate::layout_proto::HapticParams::new();
            req.set_pattern(haptic_pattern_from_token(&type_str));
            req.set_intensity(intensity);
            req.set_duration_ms(duration_ms);
            call.set_haptic(req);
        }
        ("share", "send") => {
            let title = obj_string(params_obj, "title", context)?.unwrap_or_default();
            let text = obj_string(params_obj, "text", context)?.unwrap_or_default();
            let url = obj_string(params_obj, "url", context)?.unwrap_or_default();
            let dialog_title = obj_string(params_obj, "dialogTitle", context)?
                .unwrap_or_else(|| "Share".to_string());
            extra_bytes += title.len() + text.len() + url.len() + dialog_title.len();
            let mut req = crate::layout_proto::ShareParams::new();
            req.set_title(title);
            req.set_text(text);
            req.set_url(url);
            req.set_dialog_title(dialog_title);
            let share_blob_id = obj_string(params_obj, "blobId", context)?.unwrap_or_default();
            if !share_blob_id.is_empty() {
                if !is_trusted || is_mcp_guest {
                    reject_blocked_callback(
                        callback_id,
                        "SecurityError: sharing blobs is only available on trusted routes",
                        context,
                    );
                    return Ok(None);
                }
                if !is_valid_blob_id(&share_blob_id) {
                    reject_blocked_callback(callback_id, "share: blobId is invalid", context);
                    return Ok(None);
                }
                extra_bytes += share_blob_id.len();
                req.set_blob_id(share_blob_id);
            }
            if let Some(p_obj) = params_obj {
                let files_val = p_obj.get(JsString::from("files"), context)?;
                if let Some(arr_obj) = files_val.as_object() {
                    let max_files = if is_trusted {
                        MAX_SHARE_FILES_TRUSTED
                    } else {
                        MAX_SHARE_FILES_UNTRUSTED
                    };
                    let max_total_bytes = if is_trusted {
                        MAX_SHARE_BYTES_TRUSTED
                    } else {
                        MAX_SHARE_BYTES_UNTRUSTED
                    };
                    let len = arr_obj
                        .get(JsString::from("length"), context)?
                        .to_number(context)
                        .unwrap_or(0.0);
                    let count = if len.is_finite() && len > 0.0 {
                        (len as usize).min(max_files)
                    } else {
                        0
                    };
                    let mut total_file_bytes: usize = 0;
                    for i in 0..count {
                        let elem = arr_obj.get(i, context)?;
                        let Some(f_obj) = elem.as_object() else { continue };
                        let filename = match obj_string(Some(&f_obj), "filename", context)? {
                            Some(s) if !s.is_empty() => s,
                            _ => obj_string(Some(&f_obj), "name", context)?.unwrap_or_default(),
                        };
                        let mut mime_type = match obj_string(Some(&f_obj), "mimeType", context)? {
                            Some(s) if !s.is_empty() => s,
                            _ => match obj_string(Some(&f_obj), "mime_type", context)? {
                                Some(s) if !s.is_empty() => s,
                                _ => obj_string(Some(&f_obj), "type", context)?.unwrap_or_default(),
                            },
                        };
                        let file_url =
                            obj_string(Some(&f_obj), "url", context)?.unwrap_or_default();
                        let data_val = f_obj.get(JsString::from("data"), context)?;
                        let remaining = max_total_bytes.saturating_sub(total_file_bytes);
                        let (bytes, inferred_mime) =
                            extract_share_file_data(&data_val, remaining, context)?;
                        if mime_type.is_empty() {
                            if let Some(inferred) = inferred_mime {
                                mime_type = inferred;
                            }
                        }
                        total_file_bytes = total_file_bytes.saturating_add(bytes.len());
                        extra_bytes +=
                            filename.len() + mime_type.len() + file_url.len() + (bytes.len() / 16);
                        let mut sf = crate::layout_proto::ShareFile::new();
                        sf.set_filename(filename);
                        sf.set_mime_type(mime_type);
                        if !bytes.is_empty() {
                            sf.set_data(bytes);
                        }
                        if !file_url.is_empty() {
                            sf.set_url(file_url);
                        }
                        req.files_mut().push(sf);
                    }
                }
            }
            call.set_share(req);
        }
        ("focus", "request") => {
            let target_id = match obj_string(params_obj, "targetId", context)? {
                Some(id) if !id.is_empty() => id,
                _ => obj_string(params_obj, "targetNodeId", context)?.unwrap_or_default(),
            };
            let select_all = obj_bool(params_obj, "selectAll", context)?.unwrap_or(false);
            extra_bytes += target_id.len();
            let mut req = crate::layout_proto::FocusNodeParams::new();
            req.set_target_node_id(target_id);
            req.set_select_all(select_all);
            call.set_focus(req);
        }
        ("device", "showFilePicker") => {
            let mime_types = obj_string_vec(params_obj, "mimeTypes", context)?;
            let multiple = obj_bool(params_obj, "multiple", context)?.unwrap_or(false);
            let return_handles = obj_bool(params_obj, "returnHandles", context)?.unwrap_or(false);
            if return_handles && (!is_trusted || is_mcp_guest) {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: File picker is blocked on untrusted routes",
                    context,
                );
                return Ok(None);
            }
            let mut req = crate::layout_proto::FilePickerRequest::new();
            for mime in mime_types {
                extra_bytes += mime.len();
                req.mime_types_mut().push(mime);
            }
            req.set_multiple(multiple);
            req.set_return_handles(return_handles);
            call.set_file_picker(req);
        }
        ("node", "blur" | "click" | "scrollIntoView") => {
            let target_id = obj_string(params_obj, "targetId", context)?.unwrap_or_default();
            extra_bytes += target_id.len();
            let mut req = crate::layout_proto::NodeMethodRequest::new();
            req.set_target_node_id(target_id.clone());
            match method {
                "blur" => {
                    req.set_method(crate::layout_proto::node_method_request::Method::NodeMethodBlur)
                }
                "click" => req
                    .set_method(crate::layout_proto::node_method_request::Method::NodeMethodClick),
                _ => {
                    req.set_method(
                        crate::layout_proto::node_method_request::Method::NodeMethodScrollIntoView,
                    );
                    let mut siv = crate::layout_proto::ScrollIntoViewParams::new();
                    siv.set_target_node_id(target_id);
                    siv.set_animated(obj_bool(params_obj, "animated", context)?.unwrap_or(true));
                    if let Some(block) = obj_string(params_obj, "block", context)? {
                        siv.set_align_block(block);
                    }
                    req.set_scroll_into_view(siv);
                }
            }
            call.set_node_method(req);
        }
        ("i18n", "setLocale" | "changeLanguage") => {
            let mut req = crate::layout_proto::SetLocaleParams::new();
            let locale = obj_string(params_obj, "locale", context)?.unwrap_or_default();
            let trimmed = locale.trim();
            let canonical = if trimmed.is_empty() {
                String::new()
            } else if let Some(tag) = aether_common::locale_direction::canonicalize_tag(trimmed) {
                tag
            } else {
                aether_debug!("i18n.setLocale dropped malformed locale tag");
                return Ok(None);
            };
            extra_bytes += canonical.len();
            req.set_locale(canonical);
            call.set_set_locale(req);
        }
        ("sse", "subscribe") => {
            let subscription_id =
                obj_string(params_obj, "subscriptionId", context)?.unwrap_or_default();
            let channels = obj_string_vec(params_obj, "channels", context)?;
            let raw_endpoint = obj_string(params_obj, "endpoint", context)?.unwrap_or_default();
            let endpoint = raw_endpoint.trim().to_string();
            let reconnect = obj_bool(params_obj, "reconnect", context)?.unwrap_or(true);
            if subscription_id.is_empty() || (channels.is_empty() && endpoint.is_empty()) {
                return Ok(None);
            }
            extra_bytes += subscription_id.len() + endpoint.len();
            let mut req = crate::layout_proto::SseSubscribeRequest::new();
            req.set_subscription_id(subscription_id);
            for ch in channels {
                let trimmed = ch.trim();
                if !trimmed.is_empty() {
                    extra_bytes += trimmed.len();
                    req.channels_mut().push(trimmed.to_string());
                }
            }
            if req.channels().is_empty() && endpoint.is_empty() {
                return Ok(None);
            }
            req.set_endpoint(endpoint);
            req.set_no_reconnect(!reconnect);
            call.set_sse_subscribe(req);
        }
        ("sse", "unsubscribe") => {
            let subscription_id =
                obj_string(params_obj, "subscriptionId", context)?.unwrap_or_default();
            if subscription_id.is_empty() {
                return Ok(None);
            }
            extra_bytes += subscription_id.len();
            let mut req = crate::layout_proto::SseUnsubscribeRequest::new();
            req.set_subscription_id(subscription_id);
            call.set_sse_unsubscribe(req);
        }
        ("host", "invoke") => {
            let function_id = obj_string(params_obj, "functionId", context)?.unwrap_or_default();
            if function_id.is_empty() {
                reject_blocked_callback(
                    callback_id,
                    "Aether.host: functionId must not be empty",
                    context,
                );
                return Ok(None);
            }
            if function_id.len() > SECURITY_MAX_HOST_FUNCTION_ID_BYTES {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "Aether.host: functionId exceeds maximum length of \
                         {SECURITY_MAX_HOST_FUNCTION_ID_BYTES} bytes"
                    ),
                    context,
                );
                return Ok(None);
            }
            if !is_trusted && function_id.starts_with("aether.") {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "SecurityError: reserved host function '{function_id}' is blocked on \
                         untrusted routes"
                    ),
                    context,
                );
                return Ok(None);
            }
            let args_val = match params_obj {
                Some(p) => {
                    let v = p.get(JsString::from("args"), context)?;
                    if !v.is_null_or_undefined() {
                        js_value_to_serde_json(&v, context, 0)?
                            .unwrap_or_else(|| serde_json::Value::Object(Default::default()))
                    } else {
                        serde_json::Value::Object(Default::default())
                    }
                }
                None => serde_json::Value::Object(Default::default()),
            };
            let args_obj = match args_val {
                serde_json::Value::Object(_) => args_val,
                _ => serde_json::Value::Object(Default::default()),
            };
            let args_json = args_obj.to_string();
            if args_json.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "Aether.host: args exceed maximum size of \
                         {SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes"
                    ),
                    context,
                );
                return Ok(None);
            }
            extra_bytes += function_id.len() + args_json.len();
            let mut req = crate::layout_proto::HostInvokeRequest::new();
            req.set_function_id(function_id);
            req.set_args_json(args_json);
            call.set_host_invoke(req);
        }
        ("secureStorage", "set") => {
            if !is_trusted || is_mcp_guest {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: Aether.secureStorage is only available on trusted routes",
                    context,
                );
                return Ok(None);
            }
            let key_val = params_obj
                .map(|p| p.get(JsString::from("key"), context))
                .transpose()?
                .unwrap_or_else(JsValue::undefined);
            let Some(key_js) = key_val.as_string() else {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: key must be a string",
                    context,
                );
                return Ok(None);
            };
            let Ok(key) = read_bounded_js_string(
                &JsValue::from(key_js.clone()),
                SECURITY_MAX_SECURE_STORAGE_KEY_BYTES,
                context,
            )? else {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: key is invalid",
                    context,
                );
                return Ok(None);
            };
            if !is_valid_secure_storage_key(&key) {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: key must match ^[A-Za-z0-9._-]{1,64}$",
                    context,
                );
                return Ok(None);
            }
            let val_js_v = params_obj
                .map(|p| p.get(JsString::from("value"), context))
                .transpose()?
                .unwrap_or_else(JsValue::undefined);
            let Some(val_js) = val_js_v.as_string() else {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: value must be a non-empty string",
                    context,
                );
                return Ok(None);
            };
            let Ok(value) = read_bounded_js_string(
                &JsValue::from(val_js.clone()),
                SECURITY_MAX_SECURE_STORAGE_VALUE_BYTES,
                context,
            )? else {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "Aether.secureStorage.set: value exceeds maximum size of \
                         {SECURITY_MAX_SECURE_STORAGE_VALUE_BYTES} bytes"
                    ),
                    context,
                );
                return Ok(None);
            };
            if value.is_empty() {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: value must be non-empty",
                    context,
                );
                return Ok(None);
            }
            if !is_printable_ascii(&value) {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: value must contain only printable ASCII characters \
                     (0x20-0x7E)",
                    context,
                );
                return Ok(None);
            }
            let hosts_val = params_obj
                .map(|p| p.get(JsString::from("allowedHosts"), context))
                .transpose()?
                .unwrap_or_else(JsValue::undefined);
            let Some(hosts_arr) = hosts_val.as_object().filter(|o| o.is_array()) else {
                reject_blocked_callback(
                    callback_id,
                    "Aether.secureStorage.set: options.allowedHosts must be a non-empty array",
                    context,
                );
                return Ok(None);
            };
            let hlen_f = hosts_arr
                .get(JsString::from("length"), context)?
                .to_number(context)
                .unwrap_or(0.0);
            let hlen = if hlen_f.is_finite() && hlen_f > 0.0 { hlen_f as usize } else { 0 };
            if hlen == 0 || hlen > SECURITY_MAX_SECURE_STORAGE_ALLOWED_HOSTS {
                reject_blocked_callback(
                    callback_id,
                    &format!(
                        "Aether.secureStorage.set: allowedHosts must contain 1 to \
                         {SECURITY_MAX_SECURE_STORAGE_ALLOWED_HOSTS} exact hostnames"
                    ),
                    context,
                );
                return Ok(None);
            }
            let mut normalized_hosts: Vec<String> = Vec::with_capacity(hlen);
            for i in 0..hlen {
                let item = hosts_arr.get(i, context)?;
                let Some(hs) = item.as_string() else {
                    reject_blocked_callback(
                        callback_id,
                        "Aether.secureStorage.set: allowedHosts entries must be strings",
                        context,
                    );
                    return Ok(None);
                };
                let Ok(raw_host) = read_bounded_js_string(
                    &JsValue::from(hs.clone()),
                    SECURITY_MAX_SECURE_STORAGE_HOST_BYTES,
                    context,
                )? else {
                    reject_blocked_callback(
                        callback_id,
                        "Aether.secureStorage.set: allowedHosts entry is too long",
                        context,
                    );
                    return Ok(None);
                };
                let Some(norm) = normalize_allowed_host(&raw_host) else {
                    reject_blocked_callback(
                        callback_id,
                        "Aether.secureStorage.set: allowedHosts entry must be an exact hostname \
                         without wildcards, schemes, paths, or ports",
                        context,
                    );
                    return Ok(None);
                };
                if !normalized_hosts.iter().any(|h| h == &norm) {
                    extra_bytes += norm.len();
                    normalized_hosts.push(norm);
                }
            }
            extra_bytes += key.len() + value.len();
            let mut req = crate::layout_proto::SecureStorageSetRequest::new();
            req.set_key(key);
            req.set_value(value);
            for h in normalized_hosts {
                req.allowed_hosts_mut().push(h);
            }
            call.set_secure_storage_set(req);
        }
        ("secureStorage", "has") | ("secureStorage", "remove") => {
            if !is_trusted || is_mcp_guest {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: Aether.secureStorage is only available on trusted routes",
                    context,
                );
                return Ok(None);
            }
            let key_val = params_obj
                .map(|p| p.get(JsString::from("key"), context))
                .transpose()?
                .unwrap_or_else(JsValue::undefined);
            let Some(key_js) = key_val.as_string() else {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.secureStorage.{method}: key must be a string"),
                    context,
                );
                return Ok(None);
            };
            let Ok(key) = read_bounded_js_string(
                &JsValue::from(key_js.clone()),
                SECURITY_MAX_SECURE_STORAGE_KEY_BYTES,
                context,
            )? else {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.secureStorage.{method}: key is invalid"),
                    context,
                );
                return Ok(None);
            };
            if !is_valid_secure_storage_key(&key) {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.secureStorage.{method}: key must match ^[A-Za-z0-9._-]{{1,64}}$"),
                    context,
                );
                return Ok(None);
            }
            extra_bytes += key.len();
            if method == "has" {
                let mut req = crate::layout_proto::SecureStorageHasRequest::new();
                req.set_key(key);
                call.set_secure_storage_has(req);
            } else {
                let mut req = crate::layout_proto::SecureStorageRemoveRequest::new();
                req.set_key(key);
                call.set_secure_storage_remove(req);
            }
        }
        ("blobs", "stat") | ("blobs", "release") | ("blobs", "url") => {
            if !is_trusted || is_mcp_guest {
                reject_blocked_callback(
                    callback_id,
                    "SecurityError: Aether.blobs is only available on trusted routes",
                    context,
                );
                return Ok(None);
            }
            let id_val = params_obj
                .map(|p| p.get(JsString::from("blobId"), context))
                .transpose()?
                .unwrap_or_else(JsValue::undefined);
            let Some(id_js) = id_val.as_string() else {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.blobs.{method}: blobId must be a string"),
                    context,
                );
                return Ok(None);
            };
            let Ok(blob_id) = read_bounded_js_string(&JsValue::from(id_js.clone()), 64, context)?
            else {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.blobs.{method}: blobId is invalid"),
                    context,
                );
                return Ok(None);
            };
            if !is_valid_blob_id(&blob_id) {
                reject_blocked_callback(
                    callback_id,
                    &format!("Aether.blobs.{method}: blobId is invalid"),
                    context,
                );
                return Ok(None);
            }
            extra_bytes += blob_id.len();
            if method == "stat" {
                let mut req = crate::layout_proto::BlobStatRequest::new();
                req.set_blob_id(blob_id);
                call.set_blob_stat(req);
            } else if method == "release" {
                let mut req = crate::layout_proto::BlobReleaseRequest::new();
                req.set_blob_id(blob_id);
                call.set_blob_release(req);
            } else {
                let mut req = crate::layout_proto::BlobUrlRequest::new();
                req.set_blob_id(blob_id);
                call.set_blob_url(req);
            }
        }
        _ => {
            aether_debug!("unknown plugin call {}.{} dropped", plugin, method);
            return Ok(None);
        }
    }

    let cost = (plugin.len() + method.len() + callback_id.len() + extra_bytes + 16) as u64;
    Ok(Some((call, cost)))
}

#[cfg(feature = "boa_scripting")]
static NEXT_MCP_GUEST_REQ_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(feature = "boa_scripting")]
fn write_canonical_json_value(
    val: &serde_json::Value,
    out: &mut String,
    depth: usize,
) -> Result<(), &'static str> {
    if depth > SECURITY_SCRIPT_MAX_RECURSION_DEPTH {
        return Err("Location state exceeds maximum recursion depth");
    }
    match val {
        serde_json::Value::Null => out.push_str("null"),
        serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        serde_json::Value::Number(n) => {
            out.push_str(&n.to_string());
        }
        serde_json::Value::String(s) => {
            let enc = serde_json::to_string(s).map_err(|_| "Location state is not valid JSON")?;
            out.push_str(&enc);
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical_json_value(item, out, depth + 1)?;
            }
            out.push(']');
        }
        serde_json::Value::Object(map) => {
            out.push('{');
            let mut entries: Vec<(&String, &serde_json::Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (i, (k, v)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let enc_k =
                    serde_json::to_string(k).map_err(|_| "Location state key is not valid JSON")?;
                out.push_str(&enc_k);
                out.push(':');
                write_canonical_json_value(v, out, depth + 1)?;
            }
            out.push('}');
        }
    }
    if out.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
        return Err("Location state exceeds maximum size");
    }
    Ok(())
}

/// Serializes a JS value directly into canonically key-sorted UTF-8 JSON bounded by
/// `SECURITY_SCRIPT_MAX_VALUE_BYTES` and `SECURITY_SCRIPT_MAX_RECURSION_DEPTH`.
///
/// Tracks ancestor `JsObject` identity *before* invoking `toJSON()` (matching Web
/// `router_location.ts` and `sandbox_runner.ts`), so both `{ toJSON() { return x; } }` and
/// `{ toJSON() { return { self: x }; } }` throw `TypeError: Converting circular structure to JSON`
/// instead of overflowing the worker stack inside Boa's `JSON.stringify`. Running in Rust also
/// avoids the engine's loop cap on valid `< 256 KiB` objects with `> 10,000` keys.
// Stay comfortably below `SECURITY_SCRIPT_MAX_NATIVE_WORK_UNITS` (1_000_000) so pathological
// key blocks reject with a catchable `RangeError` before tripping the script-wide work budget.
#[cfg(feature = "boa_scripting")]
const MAX_CANONICAL_JSON_SCANNED_KEY_BYTES: usize = 2 * SECURITY_SCRIPT_MAX_VALUE_BYTES;

#[cfg(feature = "boa_scripting")]
fn write_canonical_js_value(
    val: &JsValue,
    out: &mut String,
    seen: &mut Vec<JsObject>,
    scanned_key_bytes: &mut usize,
    depth: usize,
    context: &mut Context,
) -> JsResult<bool> {
    if depth > SECURITY_SCRIPT_MAX_RECURSION_DEPTH {
        return Err(JsNativeError::range()
            .with_message("Location state exceeds maximum recursion depth")
            .into());
    }
    if val.is_undefined() || val.is_symbol() {
        return Ok(false);
    }
    if val.is_null() {
        out.push_str("null");
    } else if val.is_bigint() {
        return Err(JsNativeError::typ()
            .with_message("Do not know how to serialize a BigInt")
            .into());
    } else if let Some(b) = val.as_boolean() {
        out.push_str(if b { "true" } else { "false" });
    } else if let Some(i) = val.as_i32() {
        out.push_str(&i.to_string());
    } else if let Some(n) = val.as_number() {
        if n.is_finite() {
            if n == 0.0 {
                out.push('0');
            } else {
                out.push_str(&val.to_string(context)?.to_std_string_escaped());
            }
        } else {
            out.push_str("null");
        }
    } else if let Some(s) = val.as_string() {
        // O(1) UTF-16 length fast-reject before allocating a UTF-8 copy (every UTF-16 code unit
        // produces at least one UTF-8/JSON byte).
        if s.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES
            || out.len().saturating_add(s.len()) > SECURITY_SCRIPT_MAX_VALUE_BYTES
        {
            return Err(JsNativeError::range()
                .with_message(format!(
                    "Location state exceeds maximum size ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                ))
                .into());
        }
        let raw = s.to_std_string_escaped();
        if raw.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES
            || out.len().saturating_add(raw.len()) > SECURITY_SCRIPT_MAX_VALUE_BYTES
        {
            return Err(JsNativeError::range()
                .with_message(format!(
                    "Location state exceeds maximum size ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                ))
                .into());
        }
        let enc = serde_json::to_string(&raw)
            .map_err(|_| JsNativeError::typ().with_message("Location state is not valid JSON"))?;
        out.push_str(&enc);
    } else if let Some(obj) = val.as_object() {
        if let Some(view) = boa_native_view::extract_native_view(&obj) {
            write_canonical_json_value(&view.to_json_value(), out, depth)
                .map_err(|msg| JsNativeError::range().with_message(msg))?;
        } else if obj.is_callable() {
            return Ok(false);
        } else {
            if seen.iter().any(|o| JsObject::equals(o, &obj)) {
                return Err(JsNativeError::typ()
                    .with_message("Converting circular structure to JSON")
                    .into());
            }
            seen.push(obj.clone());
            let step = (|| -> JsResult<bool> {
                let to_json = obj.get(JsString::from("toJSON"), context)?;
                if let Some(to_json_fn) = to_json.as_object().filter(|f| f.is_callable()) {
                    let replaced = to_json_fn.call(val, &[], context)?;
                    return write_canonical_js_value(
                        &replaced,
                        out,
                        seen,
                        scanned_key_bytes,
                        depth + 1,
                        context,
                    );
                }
                if obj.is_array() {
                    let len_f = obj
                        .get(JsString::from("length"), context)?
                        .to_number(context)
                        .unwrap_or(0.0);
                    let len = if len_f.is_finite() && len_f > 0.0 { len_f as usize } else { 0 };
                    if len > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                        return Err(JsNativeError::range()
                            .with_message(format!(
                                "Location state exceeds maximum size \
                                 ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                            ))
                            .into());
                    }
                    check_script_budget("native_canonical_json_array", (len as u64).max(1))?;
                    out.push('[');
                    for i in 0..len {
                        if i > 0 {
                            out.push(',');
                        }
                        let elem = obj.get(i, context)?;
                        if !write_canonical_js_value(
                            &elem,
                            out,
                            seen,
                            scanned_key_bytes,
                            depth + 1,
                            context,
                        )? {
                            out.push_str("null");
                        }
                        if out.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                            return Err(JsNativeError::range()
                                .with_message(format!(
                                    "Location state exceeds maximum size \
                                     ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                                ))
                                .into());
                        }
                    }
                    out.push(']');
                    return Ok(true);
                }
                let keys_val = boa_engine::builtins::object::OrdinaryObject::keys(
                    &JsValue::undefined(),
                    &[val.clone()],
                    context,
                )?;
                let mut keys: Vec<String> = Vec::new();
                if let Some(keys_arr) = keys_val.as_object() {
                    let klen_f = keys_arr
                        .get(JsString::from("length"), context)?
                        .to_number(context)
                        .unwrap_or(0.0);
                    let klen =
                        if klen_f.is_finite() && klen_f > 0.0 { klen_f as usize } else { 0 };
                    if klen > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                        return Err(JsNativeError::range()
                            .with_message(format!(
                                "Location state exceeds maximum size \
                                 ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                            ))
                            .into());
                    }
                    check_script_budget("native_canonical_json_object", (klen as u64).max(1))?;
                    keys.reserve(klen.min(4096));
                    for i in 0..klen {
                        let kv = keys_arr.get(i, context)?;
                        let ks = kv.to_string(context)?;
                        // Fast-reject before converting to UTF-8 and cap cumulative scanned key
                        // bytes so objects with many large `undefined`-valued keys cannot OOM.
                        if ks.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES
                            || scanned_key_bytes.saturating_add(ks.len())
                                > MAX_CANONICAL_JSON_SCANNED_KEY_BYTES
                        {
                            return Err(JsNativeError::range()
                                .with_message(format!(
                                    "Location state exceeds maximum size \
                                     ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                                ))
                                .into());
                        }
                        let k = ks.to_std_string_escaped();
                        let charged = k.len().max(1);
                        *scanned_key_bytes = scanned_key_bytes.saturating_add(charged);
                        if k.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES
                            || *scanned_key_bytes > MAX_CANONICAL_JSON_SCANNED_KEY_BYTES
                        {
                            return Err(JsNativeError::range()
                                .with_message(format!(
                                    "Location state exceeds maximum size \
                                     ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                                ))
                                .into());
                        }
                        check_script_budget("native_canonical_json_key", charged as u64)?;
                        keys.push(k);
                    }
                }
                keys.sort_unstable();
                out.push('{');
                let mut written = false;
                for k in keys {
                    let pv = obj.get(JsString::from(k.as_str()), context)?;
                    let checkpoint = out.len();
                    if written {
                        out.push(',');
                    }
                    let enc_k = serde_json::to_string(&k).map_err(|_| {
                        JsNativeError::typ().with_message("Location state key is not valid JSON")
                    })?;
                    out.push_str(&enc_k);
                    out.push(':');
                    if out.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                        return Err(JsNativeError::range()
                            .with_message(format!(
                                "Location state exceeds maximum size \
                                 ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                            ))
                            .into());
                    }
                    if write_canonical_js_value(
                        &pv,
                        out,
                        seen,
                        scanned_key_bytes,
                        depth + 1,
                        context,
                    )? {
                        written = true;
                        if out.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                            return Err(JsNativeError::range()
                                .with_message(format!(
                                    "Location state exceeds maximum size \
                                     ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
                                ))
                                .into());
                        }
                    } else {
                        out.truncate(checkpoint);
                    }
                }
                out.push('}');
                Ok(true)
            })();
            seen.pop();
            if !step? {
                return Ok(false);
            }
        }
    } else {
        return Ok(false);
    }
    if out.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
        return Err(JsNativeError::range()
            .with_message(format!(
                "Location state exceeds maximum size ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)"
            ))
            .into());
    }
    Ok(true)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_canonical_json(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let val = args.first().cloned().unwrap_or_else(JsValue::undefined);
    let mut out = String::new();
    let mut seen = Vec::new();
    let mut scanned_key_bytes = 0usize;
    if !write_canonical_js_value(&val, &mut out, &mut seen, &mut scanned_key_bytes, 0, context)? {
        return Ok(JsValue::undefined());
    }
    Ok(JsValue::from(JsString::from(out)))
}

/// Returns the active `StateStore`'s monotonic identity, location epoch, and initial route URL
/// for `__aether_router_loc__` without mutating `touched_state` or exposing `sys.*` directly.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_router_loc_context(
    _this: &JsValue,
    _args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let (store_id, epoch, route, active_route) = CURRENT_STATE.with(|cell| {
        if let Some(ref state) = *cell.borrow() {
            let sid = state.state_store.store_id.to_string();
            let base_epoch =
                state.state_store.location_epoch.load(std::sync::atomic::Ordering::Relaxed);
            let native_epoch =
                state.state_store.get_state("_aether_loc_epoch".to_string()).unwrap_or_default();
            let ep = format!("{base_epoch}:{native_epoch}");
            let active =
                state.state_store.get_state("sys.active_route".to_string()).unwrap_or_default();
            let r = state
                .state_store
                .get_state("_aether_loc_route".to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| active.clone());
            (sid, ep, r, active)
        } else {
            ("0".to_string(), "0:".to_string(), String::new(), String::new())
        }
    });
    let attr = Attribute::READONLY | Attribute::ENUMERABLE;
    let obj = ObjectInitializer::new(context)
        .property(JsString::from("storeId"), JsString::from(store_id), attr)
        .property(JsString::from("epoch"), JsString::from(epoch), attr)
        .property(JsString::from("route"), JsString::from(route), attr)
        .property(JsString::from("activeRoute"), JsString::from(active_route), attr)
        .build();
    Ok(obj.into())
}

/// `__aether_take_host_event__(types)`: the oldest held event of one of `types`
/// as `{type, payload, more}`, `null` when there is none, or `undefined` when
/// this script gets no host events at all.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_take_host_event(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    ensure_mutable_invocation_mode("onHostEvent")?;
    let mut types = Vec::new();
    if let Some(list) = args.first().and_then(|v| v.as_object()) {
        let len = list.get(JsString::from("length"), context)?.to_length(context)?;
        for i in 0..len.min(64) {
            types.push(list.get(i, context)?.to_string(context)?.to_std_string_escaped());
        }
    }
    check_script_budget("native_take_host_event", 1 + types.len() as u64)?;
    let taken = CURRENT_STATE.with(|cell| {
        let state = cell.borrow();
        let state = state.as_ref()?;
        let store = &state.state_store;
        let allowed = state.is_trusted
            && !state.namespace.starts_with("mcp_app:")
            && store.accepts_host_events();
        allowed.then(|| store.take_host_event(&types))
    });
    let Some(taken) = taken else { return Ok(JsValue::undefined()) };
    let Some((event_type, payload, more)) = taken else { return Ok(JsValue::null()) };
    let attr = Attribute::READONLY | Attribute::ENUMERABLE;
    Ok(ObjectInitializer::new(context)
        .property(JsString::from("type"), JsString::from(event_type), attr)
        .property(JsString::from("payload"), JsString::from(payload), attr)
        .property(JsString::from("more"), more, attr)
        .build()
        .into())
}

#[cfg(feature = "boa_scripting")]
fn reject_blocked_callback(callback_id: &str, message: &str, context: &mut Context) {
    if callback_id.is_empty() {
        return;
    }
    let err_obj = ObjectInitializer::new(context)
        .property(JsString::from("status"), JsString::from("error"), Attribute::all())
        .property(JsString::from("error"), JsString::from(message), Attribute::all())
        .build();
    if let Ok(val) =
        context.global_object().get(JsString::from("_aether_resolve_callback"), context)
    {
        if let Some(fn_obj) = val.as_object() {
            let _ = fn_obj.call(
                &JsValue::undefined(),
                &[
                    JsValue::from(JsString::from(callback_id)),
                    JsValue::from(false),
                    JsValue::from(err_obj),
                ],
                context,
            );
        }
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_mcp_app_call(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    ensure_mutable_invocation_mode("Aether.mcpApp")?;
    let method = arg_string(args, 0, context)?.unwrap_or_default();
    let expects_reply = args.get(2).is_some_and(|v| v.to_boolean());
    let params_val = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?
            .unwrap_or_else(|| serde_json::Value::Object(Default::default())),
        _ => serde_json::Value::Object(Default::default()),
    };
    let params_bytes = params_val.to_string();
    check_value_size("native_mcp_app_call", &params_bytes)?;
    check_script_budget("native_mcp_app_call", byte_cost(&method, &params_bytes) + 16)?;
    if method.is_empty() {
        return Ok(JsValue::from(JsString::from("")));
    }
    let (callback_id, message) = if expects_reply {
        let req_id = NEXT_MCP_GUEST_REQ_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let cb_id = format!("mcp_cb_{req_id}");
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params_val,
        })
        .to_string();
        (cb_id, msg)
    } else {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params_val,
        })
        .to_string();
        (String::new(), msg)
    };
    let queued = CURRENT_STATE.with(|cell| {
        if let Some(ref mut state) = *cell.borrow_mut() {
            state.touched_state = true;
            state.state_store.mcp_app_enqueue_guest_request(callback_id.clone(), message)
        } else {
            false
        }
    });
    if !queued {
        return Ok(JsValue::from(JsString::from("")));
    }
    if expects_reply {
        Ok(JsValue::from(JsString::from(callback_id)))
    } else {
        Ok(JsValue::from(JsString::from("ok")))
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_enqueue_plugin(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    ensure_mutable_invocation_mode("pluginCall")?;
    let plugin = arg_string(args, 0, context)?.unwrap_or_default();
    let method = arg_string(args, 1, context)?.unwrap_or_default();
    let callback_id = arg_string(args, 2, context)?.unwrap_or_default();
    if callback_id.starts_with("rloc_") && !(plugin == "router" && method == "locationSubscribe") {
        reject_blocked_callback(
            &callback_id,
            "SecurityError: callbackId may not use reserved 'rloc_' prefix",
            context,
        );
        return Ok(JsValue::undefined());
    }
    if callback_id.starts_with("hev_") && !(plugin == "host" && method == "eventsSubscribe") {
        reject_blocked_callback(
            &callback_id,
            "SecurityError: callbackId may not use reserved 'hev_' prefix",
            context,
        );
        return Ok(JsValue::undefined());
    }
    if callback_id.starts_with("sse_") && !(plugin == "sse" && method == "subscribe") {
        reject_blocked_callback(
            &callback_id,
            "SecurityError: callbackId may not use reserved 'sse_' prefix",
            context,
        );
        return Ok(JsValue::undefined());
    }
    if callback_id.starts_with("sec_") && plugin != "secureStorage" {
        reject_blocked_callback(
            &callback_id,
            "SecurityError: callbackId may not use reserved 'sec_' prefix",
            context,
        );
        return Ok(JsValue::undefined());
    }
    if callback_id.starts_with("blob_") && plugin != "blobs" {
        reject_blocked_callback(
            &callback_id,
            "SecurityError: callbackId may not use reserved 'blob_' prefix",
            context,
        );
        return Ok(JsValue::undefined());
    }
    let params_obj = args.get(3).and_then(|v| v.as_object());
    let fetch_url = if plugin == "http" && method == "fetch" {
        Some(obj_string(params_obj.as_ref(), "url", context)?.unwrap_or_default())
    } else {
        None
    };
    let fetch_has_secret_headers = if plugin == "http" && method == "fetch" {
        let opt_val = params_obj
            .as_ref()
            .map(|p| p.get(JsString::from("options"), context))
            .transpose()?
            .and_then(|v| v.as_object())
            .map(|o| o.get(JsString::from("secretHeaders"), context))
            .transpose()?;
        let direct_val = params_obj
            .as_ref()
            .map(|p| p.get(JsString::from("secretHeaders"), context))
            .transpose()?;
        let sh = opt_val
            .filter(|v| !v.is_null_or_undefined())
            .or(direct_val)
            .unwrap_or_else(JsValue::undefined);
        !sh.is_null_or_undefined()
            && !sh.as_object().is_some_and(|o| {
                o.is_array()
                    && o.get(JsString::from("length"), context)
                        .ok()
                        .and_then(|l| l.to_number(context).ok())
                        .is_some_and(|n| n == 0.0)
            })
    } else {
        false
    };

    let is_host_invoke = plugin == "host" && method == "invoke";
    let is_secure_storage = plugin == "secureStorage";
    let is_blobs = plugin == "blobs";
    let fetch_has_blob_opts = if plugin == "http" && method == "fetch" {
        let opt_obj = params_obj
            .as_ref()
            .map(|p| p.get(JsString::from("options"), context))
            .transpose()?
            .and_then(|v| v.as_object());
        let rt = obj_string(opt_obj.as_ref(), "responseType", context)?
            .filter(|s| !s.is_empty())
            .or_else(|| obj_string(params_obj.as_ref(), "responseType", context).ok().flatten())
            .unwrap_or_default();
        let has_rt_blob = rt.trim().eq_ignore_ascii_case("blob");
        let has_field = |k: &str, ctx: &mut Context| -> JsResult<bool> {
            let v1 = opt_obj.as_ref().map(|o| o.get(JsString::from(k), ctx)).transpose()?;
            let v2 = params_obj.as_ref().map(|p| p.get(JsString::from(k), ctx)).transpose()?;
            let v = v1.filter(|x| !x.is_null_or_undefined()).or(v2);
            let Some(val) = v else { return Ok(false) };
            if val.is_null_or_undefined() {
                return Ok(false);
            }
            if let Some(s) = val.as_string() {
                return Ok(!s.is_empty());
            }
            if let Some(o) = val.as_object() {
                if o.is_array() {
                    let n = o
                        .get(JsString::from("length"), ctx)
                        .ok()
                        .and_then(|l| l.to_number(ctx).ok())
                        .unwrap_or(0.0);
                    return Ok(n > 0.0);
                }
            }
            Ok(true)
        };
        has_rt_blob
            || has_field("bodyBlobId", context)?
            || has_field("bodyMultipart", context)?
            || has_field("bodyBlobSubstitutions", context)?
    } else {
        false
    };
    let share_has_blob_id = plugin == "share"
        && method == "send"
        && obj_string(params_obj.as_ref(), "blobId", context)?.is_some_and(|s| !s.is_empty());
    let mut blocked_reason: Option<&'static str> = None;
    let mut is_trusted = false;
    let mut is_mcp_guest = false;
    let allowed = CURRENT_STATE.with(|cell| {
        if let Some(ref state) = *cell.borrow() {
            is_trusted = state.is_trusted;
            is_mcp_guest = state.state_store.is_mcp_app_guest();
            if is_secure_storage {
                if !is_trusted || is_mcp_guest {
                    blocked_reason = Some(
                        "SecurityError: Aether.secureStorage is only available on trusted routes",
                    );
                    return false;
                }
                if state.plugin_calls.len() >= SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
                    blocked_reason =
                        Some("Aether.secureStorage: plugin call batch limit exceeded");
                    return false;
                }
                return true;
            }
            if fetch_has_secret_headers && (!is_trusted || is_mcp_guest) {
                blocked_reason =
                    Some("SecurityError: secretHeaders are only allowed on trusted routes");
                return false;
            }
            if is_blobs {
                if !is_trusted || is_mcp_guest {
                    blocked_reason =
                        Some("SecurityError: Aether.blobs is only available on trusted routes");
                    return false;
                }
                if state.plugin_calls.len() >= SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
                    blocked_reason = Some("Aether.blobs: plugin call batch limit exceeded");
                    return false;
                }
                return true;
            }
            if fetch_has_blob_opts && (!is_trusted || is_mcp_guest) {
                blocked_reason =
                    Some("SecurityError: blob fetch options are only allowed on trusted routes");
                return false;
            }
            if share_has_blob_id && (!is_trusted || is_mcp_guest) {
                blocked_reason =
                    Some("SecurityError: sharing blobs is only available on trusted routes");
                return false;
            }
            if is_host_invoke {
                if state.state_store.is_mcp_app_guest() {
                    blocked_reason =
                        Some("SecurityError: Aether.host is blocked inside MCP App guests");
                    return false;
                }
                if state.plugin_calls.len() >= SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
                    blocked_reason = Some("Aether.host: plugin call batch limit exceeded");
                    return false;
                }
                // Per-function `allowUntrusted` in each client's HostFunctionRegistry is the
                // trust gate (matching declarative `INVOKE_HOST_FUNCTION` and Web `Aether.host`);
                // reserved `aether.*` IDs are rejected for untrusted routes in `build_plugin_call`.
                return true;
            }
            if !state.is_trusted && state.state_store.is_mcp_app_guest() {
                if let Some(ref url) = fetch_url {
                    if !state.state_store.mcp_app_is_connect_allowed(url.clone()) {
                        aether_debug!(
                            "MCP App guest {:?} blocked http.fetch by connectDomains: {}",
                            state.namespace,
                            url
                        );
                        blocked_reason = Some("Blocked by MCP App connectDomains policy");
                        return false;
                    }
                    return state.plugin_calls.len() < SECURITY_MAX_PLUGIN_CALLS_PER_BATCH;
                }
            }
            if !state.is_trusted && !plugin_allowed(&state.allowed_rpc, &plugin, &method) {
                aether_debug!(
                    "script namespace {:?} dropped unauthorized plugin call {}.{}",
                    state.namespace,
                    plugin,
                    method
                );
                return false;
            }
            state.plugin_calls.len() < SECURITY_MAX_PLUGIN_CALLS_PER_BATCH
        } else {
            if is_host_invoke {
                blocked_reason = Some("Aether.host: no active script state");
            } else if is_secure_storage {
                blocked_reason = Some("Aether.secureStorage: no active script state");
            } else if is_blobs {
                blocked_reason = Some("Aether.blobs: no active script state");
            }
            false
        }
    });
    if !allowed {
        if let Some(reason) = blocked_reason {
            reject_blocked_callback(&callback_id, reason, context);
        }
        return Ok(JsValue::undefined());
    }

    if let Some((call, cost)) = build_plugin_call(
        &plugin,
        &method,
        &callback_id,
        params_obj.as_ref(),
        is_trusted,
        is_mcp_guest,
        context,
    )? {
        check_script_budget("native_enqueue_plugin", cost)?;
        let pushed = CURRENT_STATE.with(|cell| {
            if let Some(ref mut state) = *cell.borrow_mut() {
                if state.plugin_calls.len() < SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
                    state.plugin_calls.push(call);
                    return true;
                }
            }
            false
        });
        if !pushed && is_host_invoke {
            reject_blocked_callback(
                &callback_id,
                "Aether.host: plugin call batch limit exceeded",
                context,
            );
        }
    }

    Ok(JsValue::undefined())
}

/// Truncates `msg` to `SECURITY_SCRIPT_MAX_CONSOLE_BYTES` at a char boundary.
#[cfg(feature = "boa_scripting")]
pub(crate) fn clamp_console_message(mut msg: String) -> String {
    if msg.len() <= SECURITY_SCRIPT_MAX_CONSOLE_BYTES {
        return msg;
    }
    let mut cut = SECURITY_SCRIPT_MAX_CONSOLE_BYTES;
    while cut > 0 && !msg.is_char_boundary(cut) {
        cut -= 1;
    }
    msg.truncate(cut);
    msg.push_str("...");
    msg
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_console_log(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let level = arg_string(args, 0, context)?.unwrap_or_else(|| "log".to_string());
    let msg = clamp_console_message(arg_string(args, 1, context)?.unwrap_or_default());
    check_script_budget("native_console_log", byte_cost(&level, &msg))?;

    match level.as_str() {
        "error" | "warn" => aether_warn!("[Aether JS:{}] {}", level, msg),
        _ => aether_debug!("[Aether JS:{}] {}", level, msg),
    }

    Ok(JsValue::undefined())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_format_number(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_format_number", 64)?;
    let num = match args.first() {
        None => f64::NAN,
        Some(v) if v.is_undefined() || v.is_null() => f64::NAN,
        Some(v) => {
            if let Some(js_str) = v.as_string() {
                let s = js_str.to_std_string_escaped();
                if s.trim().is_empty() {
                    f64::NAN
                } else {
                    v.to_number(context).unwrap_or(f64::NAN)
                }
            } else {
                v.to_number(context).unwrap_or(f64::NAN)
            }
        }
    };

    let first_opt = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?,
        _ => None,
    };
    let second_opt = match args.get(2) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?,
        _ => None,
    };
    let options = aether_common::number_format::NumberFormatOptions::from_json_args(
        first_opt.as_ref(),
        second_opt.as_ref(),
    );

    let store_opt = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        Some(state.state_store.clone())
    });

    let formatted = match store_opt {
        Some(store) => store.format_number(num, options),
        None => {
            let mut opts = options;
            opts.normalize();
            aether_common::number_format::format_number_fallback(num, &opts)
        }
    };
    check_script_budget("native_format_number_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

/// `parseNumber(text, options?)` for scripts: see the `parseNumber` binding operation.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_parse_number(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_parse_number", 64)?;
    let text = match args.first() {
        Some(v) if v.is_number() => return Ok(v.clone()),
        Some(v) if v.is_string() => {
            v.as_string().map(|s| s.to_std_string_escaped()).unwrap_or_default()
        }
        _ => return Ok(JsValue::null()),
    };
    let raw_opt = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?,
        _ => None,
    };
    let Some(raw) = raw_opt else {
        return Ok(aether_common::number_format::parse_number_strict(&text)
            .map_or(JsValue::null(), JsValue::from));
    };
    let mut options =
        aether_common::number_format::NumberFormatOptions::from_json_args(Some(&raw), None);
    let percent = options.style.as_deref() == Some("percent");
    let store_opt = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        Some(state.state_store.clone())
    });
    let probe_opts = aether_common::number_format::parse_separator_probe_options(&options);
    let (separators, affixes) = match store_opt {
        Some(store) => (store.format_number(1234.5, probe_opts), store.format_number(0.0, options)),
        None => {
            options.normalize();
            (
                aether_common::number_format::format_number_fallback(1234.5, &probe_opts),
                aether_common::number_format::format_number_fallback(0.0, &options),
            )
        }
    };
    Ok(aether_common::number_format::parse_number_localized(&text, &separators, &affixes, percent)
        .map_or(JsValue::null(), JsValue::from))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_to_fixed(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_to_fixed", 32)?;
    let num = match args.first() {
        None => f64::NAN,
        Some(v) if v.is_undefined() || v.is_null() => f64::NAN,
        Some(v) => {
            if let Some(js_str) = v.as_string() {
                let s = js_str.to_std_string_escaped();
                if s.trim().is_empty() {
                    f64::NAN
                } else {
                    v.to_number(context).unwrap_or(f64::NAN)
                }
            } else {
                v.to_number(context).unwrap_or(f64::NAN)
            }
        }
    };

    let digits = match args.get(1) {
        None => None,
        Some(v) if v.is_undefined() || v.is_null() => None,
        Some(v) => Some(v.to_number(context).unwrap_or(0.0)),
    };

    let formatted = aether_common::number_format::format_to_fixed(num, digits);
    check_script_budget("native_to_fixed_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

/// The first argument as a trimmed string (`undefined`/`null` become empty).
#[cfg(feature = "boa_scripting")]
pub(crate) fn locale_tag_arg(args: &[JsValue], context: &mut Context) -> JsResult<String> {
    let raw = match args.first() {
        Some(v) if !v.is_undefined() && !v.is_null() => {
            v.to_string(context)?.to_std_string_escaped()
        }
        _ => String::new(),
    };
    check_script_budget("native_locale_tag_in", raw.len() as u64)?;
    Ok(raw.trim().to_string())
}

/// `i18n.dir(tag)`: the direction `common::locale_direction` gives the tag, so
/// Boa agrees with the server's `sys.dir` and the compiler's constant fold.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_locale_direction(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_locale_direction", 16)?;
    let tag = locale_tag_arg(args, context)?;
    let dir = aether_common::locale_direction::direction_for_tag(&tag);
    Ok(JsValue::from(JsString::from(dir.as_str())))
}

/// The canonical BCP 47 form of a tag, or `""` when it is not well formed.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_canonical_locale(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_canonical_locale", 16)?;
    let tag = locale_tag_arg(args, context)?;
    let canonical = aether_common::locale_direction::canonicalize_tag(&tag).unwrap_or_default();
    Ok(JsValue::from(JsString::from(canonical)))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_format_date_time(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_format_date_time", 64)?;
    let now_ms = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or(0.0)
    };
    let epoch_ms = match args.first() {
        None => now_ms(),
        Some(v) if v.is_undefined() || v.is_null() => now_ms(),
        Some(v) => {
            if let Some(js_str) = v.as_string() {
                let s = js_str.to_std_string_escaped();
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    now_ms()
                } else {
                    let parsed_num = aether_common::number_format::js_string_to_number(trimmed);
                    if parsed_num.is_finite() {
                        parsed_num
                    } else {
                        crate::ast_evaluator::parse_iso_date_to_epoch_ms(trimmed)
                            .map(|ms| ms as f64)
                            .unwrap_or_else(now_ms)
                    }
                }
            } else {
                let n = v.to_number(context).unwrap_or(f64::NAN);
                if n.is_finite() {
                    n
                } else {
                    now_ms()
                }
            }
        }
    };

    let first_opt = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?,
        _ => None,
    };
    let second_opt = match args.get(2) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?,
        _ => None,
    };
    let options = aether_common::number_format::DateTimeFormatOptions::from_json_args(
        first_opt.as_ref(),
        second_opt.as_ref(),
    );

    let store_opt = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        Some(state.state_store.clone())
    });

    let formatted = match store_opt {
        Some(store) => store.format_date_time(epoch_ms, options),
        None => crate::ast_evaluator::format_epoch_ms_with_options(epoch_ms as i64, &options),
    };
    check_script_budget("native_format_date_time_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

/// The current script's `StateStore`, marking the run as state-touching (the
/// formatters read `sys.deviceLocale`).
#[cfg(feature = "boa_scripting")]
pub(crate) fn current_formatting_store() -> Option<std::sync::Arc<crate::StateStore>> {
    CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        Some(state.state_store.clone())
    })
}

/// `formatRelativeTime(value, unit, options?)`.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_format_relative_time(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_format_relative_time", 64)?;
    let value = match args.first() {
        Some(v) if !v.is_undefined() && !v.is_null() => v.to_number(context).unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    let unit = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => {
            v.to_string(context)?.to_std_string_escaped()
        }
        _ => "day".to_string(),
    };
    check_script_budget("native_format_relative_time_in", unit.len() as u64)?;
    let options = match args.get(2) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?
            .map(|j| {
                aether_common::relative_list_format::RelativeTimeFormatOptions::from_json_value(&j)
            })
            .unwrap_or_default(),
        _ => Default::default(),
    };
    let formatted = match current_formatting_store() {
        Some(store) => store.format_relative_time(value, &unit, options),
        None => aether_common::relative_list_format::format_relative_time_fallback(
            value, &unit, &options,
        ),
    };
    check_script_budget("native_format_relative_time_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

/// `formatList(items, options?)`.
#[cfg(feature = "boa_scripting")]
pub(crate) fn native_format_list(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_format_list", 64)?;
    let items = match args.first() {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?
            .map(|j| aether_common::relative_list_format::list_items_from_json(&j))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    check_script_budget(
        "native_format_list_in",
        items.iter().map(|s| s.len() as u64).sum::<u64>(),
    )?;
    let options = match args.get(1) {
        Some(v) if !v.is_undefined() && !v.is_null() => js_value_to_serde_json(v, context, 0)?
            .map(|j| aether_common::relative_list_format::ListFormatOptions::from_json_value(&j))
            .unwrap_or_default(),
        _ => Default::default(),
    };
    let formatted = match current_formatting_store() {
        Some(store) => store.format_list(items, options),
        None => aether_common::relative_list_format::format_list_fallback(&items, &options),
    };
    check_script_budget("native_format_list_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

/// Reads a numeric argument. Non-finite values are passed through: canvas
/// methods ignore calls with non-finite arguments, and the encoder does so.
#[cfg(feature = "boa_scripting")]
#[inline]
pub(crate) fn arg_f32(args: &[JsValue], idx: usize, context: &mut Context) -> JsResult<f32> {
    match args.get(idx) {
        Some(v) => Ok(v.to_number(context)? as f32),
        None => Ok(0.0),
    }
}

/// Reads a gradient handle; negative / non-integral ids (e.g. the `-1` from a
/// capped `createLinearGradient`) are `None`.
#[cfg(feature = "boa_scripting")]
pub(crate) fn arg_gradient_id(args: &[JsValue], context: &mut Context) -> JsResult<Option<usize>> {
    let id = match args.get(1) {
        Some(v) => v.to_number(context)?,
        None => return Ok(None),
    };
    Ok((id.is_finite() && id >= 0.0 && id.fract() == 0.0).then_some(id as usize))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_canvas_op(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("canvas_op", 1)?;
    let op = args.first().and_then(|v| v.as_i32()).unwrap_or(0);
    let mut ret_val = JsValue::undefined();

    match op {
        1 => CANVAS_ENCODER.with(|c| c.borrow_mut().save()),
        2 => CANVAS_ENCODER.with(|c| c.borrow_mut().restore()),
        3 | 9 => {
            let a = arg_f32(args, 1, context)?;
            let b = arg_f32(args, 2, context)?;
            let c_val = arg_f32(args, 3, context)?;
            let d = arg_f32(args, 4, context)?;
            let e = arg_f32(args, 5, context)?;
            let f = arg_f32(args, 6, context)?;
            CANVAS_ENCODER.with(|c| {
                let mut enc = c.borrow_mut();
                if op == 3 {
                    enc.transform(a, b, c_val, d, e, f);
                } else {
                    enc.set_transform(a, b, c_val, d, e, f);
                }
            });
        }
        26 => CANVAS_ENCODER.with(|c| c.borrow_mut().reset_transform()),
        4 => {
            let tx = arg_f32(args, 1, context)?;
            let ty = arg_f32(args, 2, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().translate(tx, ty));
        }
        5 => {
            let rad = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().rotate(rad));
        }
        6 => {
            let sx = arg_f32(args, 1, context)?;
            let sy = arg_f32(args, 2, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().scale(sx, sy));
        }
        7 => {
            let alpha = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_global_alpha(alpha));
        }
        8 => {
            let mode = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_blend_mode_str(&mode));
        }
        10 => {
            let color = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_fill_color_str(&color));
        }
        11 => {
            let color = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_stroke_color_str(&color));
        }
        12 => {
            let x0 = arg_f32(args, 1, context)?;
            let y0 = arg_f32(args, 2, context)?;
            let x1 = arg_f32(args, 3, context)?;
            let y1 = arg_f32(args, 4, context)?;
            let id = CANVAS_ENCODER.with(|c| c.borrow_mut().create_linear_gradient(x0, y0, x1, y1));
            // `usize::MAX` = gradient cap reached; `-1` makes later ops no-ops.
            ret_val = JsValue::from(i32::try_from(id).unwrap_or(-1));
        }
        13 => {
            let x0 = arg_f32(args, 1, context)?;
            let y0 = arg_f32(args, 2, context)?;
            let r0 = arg_f32(args, 3, context)?;
            let x1 = arg_f32(args, 4, context)?;
            let y1 = arg_f32(args, 5, context)?;
            let r1 = arg_f32(args, 6, context)?;
            let id = CANVAS_ENCODER
                .with(|c| c.borrow_mut().create_radial_gradient(x0, y0, r0, x1, y1, r1));
            ret_val = JsValue::from(i32::try_from(id).unwrap_or(-1));
        }
        14 => {
            let Some(grad_id) = arg_gradient_id(args, context)? else {
                return Ok(ret_val);
            };
            let offset = arg_f32(args, 2, context)?;
            let color = arg_string(args, 3, context)?.unwrap_or_default();
            CANVAS_ENCODER
                .with(|c| c.borrow_mut().add_gradient_color_stop(grad_id, offset, &color));
        }
        15 => {
            let Some(grad_id) = arg_gradient_id(args, context)? else {
                return Ok(ret_val);
            };
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_fill_gradient_id(grad_id));
        }
        16 => {
            let w = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_line_width(w));
        }
        17 => {
            let cap = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_line_cap_str(&cap));
        }
        18 => {
            let join = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_line_join_str(&join));
        }
        19 => {
            let miter = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_miter_limit(miter));
        }
        20 => {
            let mut intervals = Vec::new();
            if let Some(arr_obj) = args.get(1).and_then(|v| v.as_object()) {
                let len = arr_obj
                    .get(JsString::from("length"), context)?
                    .to_number(context)
                    .unwrap_or(0.0) as usize;
                for i in 0..len.min(16) {
                    // Invalid entries are kept so the encoder ignores the
                    // whole list, as `setLineDash` requires.
                    let elem = arr_obj.get(i, context)?.to_number(context).unwrap_or(f64::NAN);
                    intervals.push(elem as f32);
                }
            }
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_line_dash_segments(&intervals));
        }
        21 => {
            let phase = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_line_dash_offset(phase));
        }
        22 => {
            let blur = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_shadow_blur(blur));
        }
        23 => {
            let dx = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_shadow_offset_x(dx));
        }
        24 => {
            let dy = arg_f32(args, 1, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_shadow_offset_y(dy));
        }
        25 => {
            let color = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_shadow_color_str(&color));
        }
        30 => CANVAS_ENCODER.with(|c| c.borrow_mut().begin_path()),
        31 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().move_to(x, y));
        }
        32 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().line_to(x, y));
        }
        33 => {
            let cpx = arg_f32(args, 1, context)?;
            let cpy = arg_f32(args, 2, context)?;
            let x = arg_f32(args, 3, context)?;
            let y = arg_f32(args, 4, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().quad_to(cpx, cpy, x, y));
        }
        34 => {
            let cp1x = arg_f32(args, 1, context)?;
            let cp1y = arg_f32(args, 2, context)?;
            let cp2x = arg_f32(args, 3, context)?;
            let cp2y = arg_f32(args, 4, context)?;
            let x = arg_f32(args, 5, context)?;
            let y = arg_f32(args, 6, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().cubic_to(cp1x, cp1y, cp2x, cp2y, x, y));
        }
        35 => {
            let cx = arg_f32(args, 1, context)?;
            let cy = arg_f32(args, 2, context)?;
            let r = arg_f32(args, 3, context)?;
            let start = arg_f32(args, 4, context)?;
            let end = arg_f32(args, 5, context)?;
            let ccw = args.get(6).map_or(false, |v| v.to_boolean());
            CANVAS_ENCODER.with(|c| c.borrow_mut().arc(cx, cy, r, start, end, ccw));
        }
        36 => CANVAS_ENCODER.with(|c| c.borrow_mut().close_path()),
        37 => {
            let evenodd =
                arg_string(args, 1, context)?.map_or(false, |s| s.eq_ignore_ascii_case("evenodd"));
            CANVAS_ENCODER.with(|c| c.borrow_mut().fill(evenodd));
        }
        38 => CANVAS_ENCODER.with(|c| c.borrow_mut().stroke()),
        39 => {
            let evenodd =
                arg_string(args, 1, context)?.map_or(false, |s| s.eq_ignore_ascii_case("evenodd"));
            CANVAS_ENCODER.with(|c| c.borrow_mut().clip(evenodd));
        }
        40 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            let w = arg_f32(args, 3, context)?;
            let h = arg_f32(args, 4, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().clear_rect(x, y, w, h));
        }
        41 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            let w = arg_f32(args, 3, context)?;
            let h = arg_f32(args, 4, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().fill_rect(x, y, w, h));
        }
        42 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            let w = arg_f32(args, 3, context)?;
            let h = arg_f32(args, 4, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().stroke_rect(x, y, w, h));
        }
        43 => {
            let x = arg_f32(args, 1, context)?;
            let y = arg_f32(args, 2, context)?;
            let w = arg_f32(args, 3, context)?;
            let h = arg_f32(args, 4, context)?;
            let rx = arg_f32(args, 5, context)?;
            let ry = if args.len() > 6 { arg_f32(args, 6, context)? } else { rx };
            CANVAS_ENCODER.with(|c| c.borrow_mut().fill_round_rect(x, y, w, h, rx, ry));
        }
        44 => {
            let text = arg_string(args, 1, context)?.unwrap_or_default();
            let x = arg_f32(args, 2, context)?;
            let y = arg_f32(args, 3, context)?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().fill_text(&text, x, y));
        }
        45 => {
            let font = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_font(&font));
        }
        46 => {
            let align = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_text_align_str(&align));
        }
        47 => {
            let baseline = arg_string(args, 1, context)?.unwrap_or_default();
            CANVAS_ENCODER.with(|c| c.borrow_mut().set_text_baseline_str(&baseline));
        }
        48 => {
            let d = arg_string(args, 1, context)?.unwrap_or_default();
            check_script_budget("canvas_draw_path", (d.len() as u64 / 16).max(1))?;
            CANVAS_ENCODER.with(|c| c.borrow_mut().emit_svg_path(&d));
        }
        49 => {
            let x = args.get(1).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
            let y = args.get(2).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
            let evenodd =
                arg_string(args, 3, context)?.is_some_and(|s| s.eq_ignore_ascii_case("evenodd"));
            let seg_cost = CANVAS_ENCODER.with(|c| (c.borrow().path_segs.len() as u64 / 4).max(1));
            check_script_budget("canvas_point_in_path", seg_cost)?;
            let hit = CANVAS_ENCODER.with(|c| c.borrow().is_point_in_path(x, y, evenodd));
            ret_val = JsValue::from(hit);
        }
        _ => {}
    }

    // Past the command/byte cap the encoder drops further ops and marks the
    // frame `AE2D_FLAG_FRAME_TRUNCATED`; the draw keeps running so the
    // partial frame is still presented.
    Ok(ret_val)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_canvas_measure_text(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("canvas_measure_text", 2)?;
    let text = arg_string(args, 0, context)?.unwrap_or_default();
    let metrics = CANVAS_ENCODER.with(|c| {
        let mut enc = c.borrow_mut();
        let font = enc.current_font().to_string();
        let mut misses = enc.frame_measure_misses;
        let m = crate::text_metrics::measure_text_cached(&text, &font, &mut misses);
        enc.frame_measure_misses = misses;
        m
    });
    let attr = Attribute::all();
    let obj = ObjectInitializer::new(context)
        .property(JsString::from("width"), metrics.width as f64, attr)
        .property(JsString::from("actualBoundingBoxAscent"), metrics.ascent as f64, attr)
        .property(JsString::from("actualBoundingBoxDescent"), metrics.descent as f64, attr)
        .build();
    Ok(obj.into())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_format_message(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_format_message", 64)?;
    let key = match args.first() {
        Some(v) if !v.is_undefined() && !v.is_null() => {
            v.to_string(context)?.to_std_string_escaped()
        }
        _ => return Ok(JsValue::from(JsString::from(""))),
    };
    if key.is_empty() {
        return Ok(JsValue::from(JsString::from("")));
    }
    check_script_budget("native_format_message_key", key.len() as u64)?;

    let mut params = std::collections::BTreeMap::new();
    if let Some(second) = args.get(1) {
        if !second.is_undefined() && !second.is_null() {
            if let Some(s) = second.as_string() {
                params.insert("defaultValue".to_string(), s.to_std_string_escaped());
            } else if let Some(serde_json::Value::Object(map)) =
                js_value_to_serde_json(second, context, 0)?
            {
                for (k, v) in map {
                    let val_str = match v {
                        serde_json::Value::Null => continue,
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Bool(b) => b.to_string(),
                        serde_json::Value::Number(n) => {
                            if let Some(f) = n.as_f64() {
                                crate::ast_evaluator::js_number_to_string(f)
                            } else {
                                n.to_string()
                            }
                        }
                        other => other.to_string(),
                    };
                    params.insert(k, val_str);
                }
            }
        }
    }

    let store_opt = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        Some(state.state_store.clone())
    });

    let formatted = match store_opt {
        Some(store) => store.format_message(&key, &params),
        None => params
            .get("defaultValue")
            .cloned()
            .unwrap_or_else(|| aether_common::i18n_message::normalize_message_key(&key)),
    };
    check_script_budget("native_format_message_out", formatted.len() as u64)?;
    Ok(JsValue::from(JsString::from(formatted)))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_message_exists(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_message_exists", 16)?;
    let key = match args.first() {
        Some(v) if !v.is_undefined() && !v.is_null() => {
            v.to_string(context)?.to_std_string_escaped()
        }
        _ => return Ok(JsValue::from(false)),
    };
    if key.is_empty() {
        return Ok(JsValue::from(false));
    }
    let exists = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return false;
        };
        state.touched_state = true;
        state.state_store.has_screen_message(&key)
    });
    Ok(JsValue::from(exists))
}
