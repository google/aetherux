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

use protobuf::Parse;

/// The entries of a string-keyed proto map, in key order.
///
/// Proto maps iterate in hash order, which differs between the upb and C++
/// kernels and, on the C++ kernel, from process to process. Every place that
/// turns a map into markup, JSON or CSS goes through here, so the bytes the
/// server emits do not depend on which process rendered them. Where two maps
/// feed one attribute list (`component_props` then `html_passthrough`, or the
/// reverse), each is sorted on its own and their order is kept, because the
/// second one's keys win where they collide.
pub(in crate::html) fn sorted_map_entries<'msg, V: protobuf::MapValue>(
    map: protobuf::MapView<'msg, protobuf::ProtoString, V>,
) -> Vec<(&'msg protobuf::ProtoStr, protobuf::View<'msg, V>)> {
    if map.is_empty() {
        return Vec::new();
    }
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));
    entries
}

pub fn parse_upb_screen_from_bytes(pb_bytes: &[u8]) -> Result<layout_rust_proto::UIScreen, String> {
    let clean_bytes = crate::strip_magic_bytes(pb_bytes);
    if let Ok(s) = layout_rust_proto::UIScreen::parse(clean_bytes) {
        if s.has_root() || s.title().is_empty() {
            return Ok(s);
        }
    }
    if let Ok(resp) = layout_rust_proto::LayoutResponse::parse(clean_bytes) {
        if !resp.visual_tree().is_empty() {
            let inner_clean = crate::strip_magic_bytes(resp.visual_tree());
            if let Ok(s) = layout_rust_proto::UIScreen::parse(inner_clean) {
                return Ok(s);
            }
        }
    }
    layout_rust_proto::UIScreen::parse(clean_bytes).map_err(|e| format!("{:?}", e))
}

/// Decodes `pb_bytes` in place on the thread-local UPB arena (`UPB_DECODE_ALIAS_STRING`,
/// zero heap allocation for string/bytes fields) and invokes `f` with a borrowed
/// [`layout_rust_proto::UIScreenView`]. Falls back to unwrapping a `LayoutResponse`
/// envelope only when `pb_bytes` is not a direct `UIScreen`.
pub fn with_zero_copy_screen_view<R>(
    pb_bytes: &[u8],
    f: impl FnOnce(layout_rust_proto::UIScreenView<'_>) -> Result<R, String>,
) -> Result<R, String> {
    let clean_bytes = crate::strip_magic_bytes(pb_bytes);
    if let Some(arena) = aether_wire::UpbScreenArena::decode_in_place(clean_bytes) {
        let view = arena.view();
        if view.has_root() || view.title().is_empty() {
            return f(view);
        }
    }
    if let Ok(resp) = layout_rust_proto::LayoutResponse::parse(clean_bytes) {
        if !resp.visual_tree().is_empty() {
            let inner_clean = crate::strip_magic_bytes(resp.visual_tree());
            let arena = aether_wire::UpbScreenArena::decode_in_place(inner_clean)
                .ok_or_else(|| "Failed to decode inner UIScreen protobuf".to_string())?;
            return f(arena.view());
        }
    }
    let arena = aether_wire::UpbScreenArena::decode_in_place(clean_bytes)
        .ok_or_else(|| "Failed to decode UIScreen protobuf".to_string())?;
    f(arena.view())
}

#[allow(dead_code)]
pub(in crate::html) trait UINodePresenceExt {
    fn has_soft_wrap(&self) -> bool;
    fn has_scroll_indicator_visible(&self) -> bool;
}

impl UINodePresenceExt for layout_rust_proto::UINodeView<'_> {
    #[inline]
    fn has_soft_wrap(&self) -> bool {
        !self.soft_wrap()
    }

    #[inline]
    fn has_scroll_indicator_visible(&self) -> bool {
        !self.scroll_indicator_visible()
    }
}

/// Resolves a possibly-namespaced state key against a JSON state object.
///
/// State keys are authored with dots — `sys.search_query`, `cart.line_items` —
/// but a flat key that literally contains a dot is also legal, so that spelling
/// is tried first and an app relying on it keeps working. Only then is the key
/// walked as a path.
///
/// Without this a namespaced key resolves to nothing, which is silent: the
/// prerender simply behaves as though no query and no items were present.
pub fn lookup_state_key<'j>(
    state: &'j serde_json::Value,
    key: &str,
) -> Option<&'j serde_json::Value> {
    if key.is_empty() {
        return None;
    }
    if let Some(v) = state.get(key) {
        return Some(v);
    }
    state.pointer(&format!("/{}", key.replace('.', "/")))
}

/// A `LiteralValue` as JSON, through the shared decoder
/// (`protocol:aether_literal_json`): lists and structs natively (struct keys
/// sorted), and a `string_value` always as a string -- even one whose text
/// looks like JSON, since every producer emits lists and objects as
/// `list_value` / `struct_value` (`conformance/STATE_SEMANTICS.md`).
pub(in crate::html) fn literal_value_view_to_json(
    v: layout_rust_proto::LiteralValueView<'_>,
) -> serde_json::Value {
    aether_literal_json::literal_value_to_json(&v)
}

/// Coerces a literal to its state-string form; `list_value` / `struct_value`
/// become JSON text.
#[inline]
pub fn literal_value_to_string(v: &layout_rust_proto::LiteralValueView<'_>) -> String {
    if v.has_list_value() || v.has_struct_value() {
        literal_value_view_to_json(*v).to_string()
    } else if v.has_string_value() {
        v.string_value().to_str().unwrap_or("").to_string()
    } else if v.has_int_value() {
        format!("{}", v.int_value())
    } else if v.has_double_value() {
        format!("{}", v.double_value())
    } else if v.has_bool_value() {
        format!("{}", v.bool_value())
    } else {
        "".to_string()
    }
}

#[inline]
pub(in crate::html) fn literal_value_to_bool(v: &layout_rust_proto::LiteralValueView<'_>) -> bool {
    if v.has_bool_value() {
        v.bool_value()
    } else if v.has_string_value() {
        let s = v.string_value().to_str().unwrap_or("");
        s == "true" || s == "1"
    } else if v.has_int_value() {
        v.int_value() != 0
    } else {
        false
    }
}

/// Renders a typed `min`/`max` bound back into its HTML attribute form.
///
/// The `iso_8601` arm is already the exact text HTML wants, so it is returned
/// as-is; only the numeric arm has to be formatted.
pub(in crate::html) fn value_bound_to_string(b: &layout_rust_proto::ValueBoundView<'_>) -> String {
    if b.has_iso_8601() {
        b.iso_8601().to_str().unwrap_or("").to_string()
    } else {
        format!("{}", b.number())
    }
}
