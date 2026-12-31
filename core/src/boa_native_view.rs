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

//! Zero-copy JSON/Entity native proxy views (`AetherNativeView`) and state read/write callbacks.

#![allow(dead_code)]
use super::*;

// ---------------------------------------------------------------------------
// Opaque JsData + Native Proxy Views (AetherNativeView)
// ---------------------------------------------------------------------------

#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone)]
pub(crate) enum NativePayload {
    Json(Arc<serde_json::Value>),
    Entity(Arc<crate::entity_arena::EntityRecord>),
}

#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone)]
pub(crate) enum PathSegment {
    Key(Arc<str>),
    Index(usize),
}

/// Opaque Rust-backed handle stored inside a `JsObject` internal data slot
/// (`JsData`) and exposed to JavaScript via a native-trapped `JsProxy`.
///
/// Holds an `Arc` reference to either a parsed `serde_json::Value` tree in
/// `StateStore` or an `EntityRecord` in the store's entity arena, materializing
/// primitive values or sub-tree views lazily on property access.
#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone)]
pub(crate) struct AetherNativeView {
    pub(crate) payload: NativePayload,
    pub(crate) path: Vec<PathSegment>,
    pub(crate) is_trusted: bool,
}

#[cfg(feature = "boa_scripting")]
impl Finalize for AetherNativeView {}

// SAFETY: `AetherNativeView` holds only Rust `Arc`-managed data (`serde_json::Value`
// and `EntityRecord`) and never holds any `boa_gc::Gc` pointers.
#[cfg(feature = "boa_scripting")]
unsafe impl Trace for AetherNativeView {
    empty_trace!();
}

#[cfg(feature = "boa_scripting")]
impl JsData for AetherNativeView {}

#[cfg(feature = "boa_scripting")]
thread_local! {
    static NATIVE_CARRIER_KEY: RefCell<Option<PropertyKey>> = const { RefCell::new(None) };
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_carrier_key() -> PropertyKey {
    NATIVE_CARRIER_KEY.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some(ref k) = *guard {
            return k.clone();
        }
        let sym = JsSymbol::new(Some(JsString::from("aether.native_carrier")))
            .unwrap_or_else(JsSymbol::to_string_tag);
        let key = PropertyKey::from(sym);
        *guard = Some(key.clone());
        key
    })
}

#[cfg(feature = "boa_scripting")]
#[inline]
pub(crate) fn is_prototype_pollution_key(key: &str) -> bool {
    matches!(key, "__proto__" | "constructor" | "prototype")
}

#[cfg(feature = "boa_scripting")]
#[inline]
pub(crate) fn is_untrusted_restricted_key(key: &str) -> bool {
    key.starts_with("session.")
        || key.starts_with("sys.")
        || key.starts_with("_aether")
        || key.starts_with("__aether")
        || key == "mcp_apps"
        || key.starts_with(crate::mcp_apps::MCP_APPS_STATE_PREFIX)
}

#[cfg(feature = "boa_scripting")]
impl AetherNativeView {
    pub(crate) fn resolve_json_node(&self) -> Option<&serde_json::Value> {
        let NativePayload::Json(ref root) = self.payload else {
            return None;
        };
        let mut curr: &serde_json::Value = root.as_ref();
        for seg in &self.path {
            match (curr, seg) {
                (serde_json::Value::Object(map), PathSegment::Key(k)) => {
                    curr = map.get(k.as_ref())?;
                }
                (serde_json::Value::Array(arr), PathSegment::Index(idx)) => {
                    curr = arr.get(*idx)?;
                }
                _ => return None,
            }
        }
        Some(curr)
    }

    pub(crate) fn has_own_key(&self, key: &str) -> bool {
        if is_prototype_pollution_key(key) || (!self.is_trusted && is_untrusted_restricted_key(key))
        {
            return false;
        }
        if let Some(node) = self.resolve_json_node() {
            match node {
                serde_json::Value::Object(map) => map.contains_key(key),
                serde_json::Value::Array(arr) => {
                    if key == "length" {
                        return true;
                    }
                    key.parse::<usize>().map_or(false, |idx| idx < arr.len())
                }
                _ => false,
            }
        } else if let NativePayload::Entity(ref record) = self.payload {
            matches!(key, "id" | "entity_type" | "$type" | "version" | "$version" | "updated_at_ms")
                || record.field_value(key).is_some()
        } else {
            false
        }
    }

    pub(crate) fn to_json_value(&self) -> serde_json::Value {
        if let Some(node) = self.resolve_json_node() {
            if self.is_trusted {
                return filter_prototype_keys_json(node, true);
            }
            return filter_prototype_keys_json(node, false);
        }
        if let NativePayload::Entity(ref record) = self.payload {
            let mut map = serde_json::Map::new();
            map.insert("id".to_string(), serde_json::Value::String(record.id.clone()));
            map.insert(
                "entity_type".to_string(),
                serde_json::Value::String(record.entity_type.clone()),
            );
            map.insert(
                "version".to_string(),
                serde_json::Value::Number(serde_json::Number::from(record.version)),
            );
            for (k, ev) in record.typed_field_map() {
                if is_prototype_pollution_key(&k)
                    || (!self.is_trusted && is_untrusted_restricted_key(&k))
                {
                    continue;
                }
                if matches!(k.as_str(), "id" | "entity_type" | "version") {
                    continue;
                }
                let typed = ev.to_json_value();
                map.insert(k, filter_prototype_keys_json(&typed, self.is_trusted));
            }
            return serde_json::Value::Object(map);
        }
        serde_json::Value::Null
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn filter_prototype_keys_json(
    val: &serde_json::Value,
    is_trusted: bool,
) -> serde_json::Value {
    match val {
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if is_prototype_pollution_key(k) || (!is_trusted && is_untrusted_restricted_key(k))
                {
                    continue;
                }
                out.insert(k.clone(), filter_prototype_keys_json(v, is_trusted));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(arr) => serde_json::Value::Array(
            arr.iter().map(|v| filter_prototype_keys_json(v, is_trusted)).collect(),
        ),
        other => other.clone(),
    }
}

/// Extracts `AetherNativeView` from either a direct `JsData` holder object or a
/// `JsProxy` / `JsArray` carrier created by `create_native_view_proxy`.
#[cfg(feature = "boa_scripting")]
pub(crate) fn extract_native_view(obj: &JsObject) -> Option<AetherNativeView> {
    if let Some(view) = obj.downcast_ref::<AetherNativeView>() {
        return Some(view.clone());
    }
    let key = native_carrier_key();
    let borrowed = obj.try_borrow().ok()?;
    let desc = borrowed.properties().get(&key)?;
    let holder_obj = desc.value()?.as_object()?;
    let res = holder_obj.downcast_ref::<AetherNativeView>().map(|v| v.clone());
    res
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn create_native_view_proxy(
    view: AetherNativeView,
    context: &mut Context,
) -> JsResult<JsValue> {
    let array_len = match view.resolve_json_node() {
        Some(serde_json::Value::Array(arr)) => Some(arr.len()),
        _ => None,
    };

    let obj_proto = context.intrinsics().constructors().object().prototype();
    let holder = JsObject::from_proto_and_data(Some(obj_proto), view);
    let carrier_key = native_carrier_key();
    let carrier_desc = PropertyDescriptor::builder()
        .value(holder.clone())
        .writable(false)
        .enumerable(false)
        .configurable(true)
        .build();

    let target: JsObject = if let Some(len) = array_len {
        let arr_obj: JsObject = JsArray::new(context).into();
        arr_obj.set(JsString::from("length"), len as u32, false, context)?;
        arr_obj.insert_property(carrier_key.clone(), carrier_desc.clone());
        arr_obj
    } else {
        holder
    };

    let proxy: JsObject = JsProxy::builder(target)
        .get(native_view_get)
        .set(native_view_set)
        .has(native_view_has)
        .delete_property(native_view_delete)
        .define_property(native_view_define_property)
        .own_keys(native_view_own_keys)
        .get_own_property_descriptor(native_view_get_own_property_descriptor)
        .build(context)
        .into();

    proxy.insert_property(carrier_key, carrier_desc);
    Ok(proxy.into())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn scalar_json_to_js(val: &serde_json::Value) -> Option<JsValue> {
    match val {
        serde_json::Value::Null => Some(JsValue::null()),
        serde_json::Value::Bool(b) => Some(JsValue::from(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64().and_then(|v| i32::try_from(v).ok()) {
                Some(JsValue::from(i))
            } else {
                Some(JsValue::from(n.as_f64().unwrap_or(0.0)))
            }
        }
        serde_json::Value::String(s) => Some(JsValue::from(JsString::from(s.as_str()))),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => None,
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn materialize_child_value(
    parent: &AetherNativeView,
    segment: PathSegment,
    child_val: &serde_json::Value,
    context: &mut Context,
) -> JsResult<JsValue> {
    if let Some(scalar) = scalar_json_to_js(child_val) {
        return Ok(scalar);
    }
    let mut next_path = Vec::with_capacity(parent.path.len() + 1);
    next_path.extend_from_slice(&parent.path);
    next_path.push(segment);
    let child_view = AetherNativeView {
        payload: parent.payload.clone(),
        path: next_path,
        is_trusted: parent.is_trusted,
    };
    create_native_view_proxy(child_view, context)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_get(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_get", 1)?;
    let Some(target) = args.first().and_then(|v| v.as_object()) else {
        return Ok(JsValue::undefined());
    };
    let Some(view) = extract_native_view(&target) else {
        return Ok(JsValue::undefined());
    };
    let Some(prop) = args.get(1) else {
        return Ok(JsValue::undefined());
    };

    if let Some(sym) = prop.as_symbol() {
        return target.get(sym, context);
    }

    let key_str = prop.to_string(context)?.to_std_string_escaped();
    if is_prototype_pollution_key(&key_str)
        || (!view.is_trusted && is_untrusted_restricted_key(&key_str))
    {
        return Ok(JsValue::undefined());
    }

    if let Some(node) = view.resolve_json_node() {
        match node {
            serde_json::Value::Array(arr) => {
                if key_str == "length" {
                    return Ok(JsValue::from(arr.len() as u32));
                }
                if let Ok(idx) = key_str.parse::<usize>() {
                    if idx < arr.len() {
                        return materialize_child_value(
                            &view,
                            PathSegment::Index(idx),
                            &arr[idx],
                            context,
                        );
                    }
                    return Ok(JsValue::undefined());
                }
                return target.get(JsString::from(key_str), context);
            }
            serde_json::Value::Object(map) => {
                if let Some(child_val) = map.get(&key_str) {
                    return materialize_child_value(
                        &view,
                        PathSegment::Key(Arc::from(key_str.as_str())),
                        child_val,
                        context,
                    );
                }
                return target.get(JsString::from(key_str), context);
            }
            _ => return Ok(JsValue::undefined()),
        }
    }

    if let NativePayload::Entity(ref record) = view.payload {
        match key_str.as_str() {
            "id" => return Ok(JsValue::from(JsString::from(record.id.as_str()))),
            "entity_type" | "$type" => {
                return Ok(JsValue::from(JsString::from(record.entity_type.as_str())))
            }
            "version" | "$version" => return Ok(JsValue::from(record.version as f64)),
            "updated_at_ms" => return Ok(JsValue::from(record.updated_at_ms as f64)),
            _ => {
                if let Some(field) = record.field_value(&key_str) {
                    // The typed value (`EntityRecord::field_value`), so a string
                    // field stays a string however its text looks.
                    let parsed = field.to_json_value();
                    if let Some(scalar) = scalar_json_to_js(&parsed) {
                        return Ok(scalar);
                    }
                    let field_view = AetherNativeView {
                        payload: NativePayload::Json(Arc::new(parsed)),
                        path: Vec::new(),
                        is_trusted: view.is_trusted,
                    };
                    return create_native_view_proxy(field_view, context);
                }
                return target.get(JsString::from(key_str), context);
            }
        }
    }

    Ok(JsValue::undefined())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_set(
    _this: &JsValue,
    _args: &[JsValue],
    _context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_set", 1)?;
    Ok(JsValue::from(false))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_delete(
    _this: &JsValue,
    _args: &[JsValue],
    _context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_delete", 1)?;
    Ok(JsValue::from(false))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_define_property(
    _this: &JsValue,
    _args: &[JsValue],
    _context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_define_property", 1)?;
    Ok(JsValue::from(false))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_has(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_has", 1)?;
    let Some(target) = args.first().and_then(|v| v.as_object()) else {
        return Ok(JsValue::from(false));
    };
    let Some(view) = extract_native_view(&target) else {
        return Ok(JsValue::from(false));
    };
    let Some(prop) = args.get(1) else {
        return Ok(JsValue::from(false));
    };
    if let Some(sym) = prop.as_symbol() {
        return Ok(JsValue::from(target.has_property(sym, context)?));
    }
    let key_str = prop.to_string(context)?.to_std_string_escaped();
    if is_prototype_pollution_key(&key_str)
        || (!view.is_trusted && is_untrusted_restricted_key(&key_str))
    {
        return Ok(JsValue::from(false));
    }
    if view.has_own_key(&key_str) {
        return Ok(JsValue::from(true));
    }
    Ok(JsValue::from(target.has_property(JsString::from(key_str), context)?))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_own_keys(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_own_keys", 1)?;
    let Some(target) = args.first().and_then(|v| v.as_object()) else {
        return Ok(JsArray::new(context).into());
    };
    let Some(view) = extract_native_view(&target) else {
        return Ok(JsArray::new(context).into());
    };

    let mut keys: Vec<JsValue> = Vec::new();
    if let Some(node) = view.resolve_json_node() {
        match node {
            serde_json::Value::Array(arr) => {
                keys.reserve(arr.len() + 1);
                for i in 0..arr.len() {
                    keys.push(JsValue::from(JsString::from(i.to_string())));
                }
                keys.push(JsValue::from(JsString::from("length")));
            }
            serde_json::Value::Object(map) => {
                keys.reserve(map.len());
                for k in map.keys() {
                    if is_prototype_pollution_key(k)
                        || (!view.is_trusted && is_untrusted_restricted_key(k))
                    {
                        continue;
                    }
                    keys.push(JsValue::from(JsString::from(k.as_str())));
                }
            }
            _ => {}
        }
    } else if let NativePayload::Entity(ref record) = view.payload {
        keys.push(JsValue::from(JsString::from("id")));
        keys.push(JsValue::from(JsString::from("entity_type")));
        keys.push(JsValue::from(JsString::from("version")));
        let mut field_keys: Vec<&String> = record
            .fields
            .keys()
            .filter(|k| {
                !matches!(k.as_str(), "id" | "entity_type" | "version")
                    && !is_prototype_pollution_key(k)
                    && (view.is_trusted || !is_untrusted_restricted_key(k))
            })
            .collect();
        field_keys.sort();
        for k in field_keys {
            keys.push(JsValue::from(JsString::from(k.as_str())));
        }
    }

    check_script_budget("native_view_own_keys_items", keys.len() as u64)?;
    Ok(JsArray::from_iter(keys, context).into())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_view_get_own_property_descriptor(
    this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_view_get_own_property_descriptor", 1)?;
    let Some(target) = args.first().and_then(|v| v.as_object()) else {
        return Ok(JsValue::undefined());
    };
    let Some(view) = extract_native_view(&target) else {
        return Ok(JsValue::undefined());
    };
    let Some(prop) = args.get(1) else {
        return Ok(JsValue::undefined());
    };
    if prop.is_symbol() {
        return Ok(JsValue::undefined());
    }
    let key_str = prop.to_string(context)?.to_std_string_escaped();
    if !view.has_own_key(&key_str) {
        return Ok(JsValue::undefined());
    }

    if let Some(serde_json::Value::Array(arr)) = view.resolve_json_node() {
        if key_str == "length" {
            let desc = ObjectInitializer::new(context)
                .property(JsString::from("value"), arr.len() as u32, Attribute::all())
                .property(JsString::from("writable"), true, Attribute::all())
                .property(JsString::from("enumerable"), false, Attribute::all())
                .property(JsString::from("configurable"), false, Attribute::all())
                .build();
            return Ok(desc.into());
        }
    }

    let val = native_view_get(this, &[target.into(), prop.clone()], context)?;
    let desc = ObjectInitializer::new(context)
        .property(JsString::from("value"), val, Attribute::all())
        .property(JsString::from("writable"), true, Attribute::all())
        .property(JsString::from("enumerable"), true, Attribute::all())
        .property(JsString::from("configurable"), true, Attribute::all())
        .build();
    Ok(desc.into())
}

/// Converts a `JsValue` into a `serde_json::Value` while fast-pathing any
/// nested `AetherNativeView` proxies in $O(1)$ without executing JS property
/// enumeration on them.
#[cfg(feature = "boa_scripting")]
pub(crate) fn js_value_to_serde_json(
    val: &JsValue,
    context: &mut Context,
    depth: usize,
) -> JsResult<Option<serde_json::Value>> {
    if depth > SECURITY_SCRIPT_MAX_RECURSION_DEPTH {
        // Catchable (a RangeError, as for any too-deep value): an uncatchable
        // error would leak stack slots; see `check_script_budget`.
        return Err(JsNativeError::range()
            .with_message("js_value_to_serde_json: maximum recursion depth exceeded")
            .into());
    }
    if val.is_undefined() {
        return Ok(None);
    }
    if val.is_null() {
        return Ok(Some(serde_json::Value::Null));
    }
    if let Some(b) = val.as_boolean() {
        return Ok(Some(serde_json::Value::Bool(b)));
    }
    if let Some(i) = val.as_i32() {
        return Ok(Some(serde_json::Value::Number(serde_json::Number::from(i))));
    }
    if let Some(n) = val.as_number() {
        if n.is_finite() && n.fract() == 0.0 && n >= (i64::MIN as f64) && n < (i64::MAX as f64) {
            return Ok(Some(serde_json::Value::Number(serde_json::Number::from(n as i64))));
        }
        return Ok(Some(
            serde_json::Number::from_f64(n)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
        ));
    }
    if let Some(s) = val.as_string() {
        return Ok(Some(serde_json::Value::String(s.to_std_string_escaped())));
    }
    if let Some(obj) = val.as_object() {
        if let Some(view) = extract_native_view(&obj) {
            return Ok(Some(view.to_json_value()));
        }
        if obj.is_callable() {
            return Ok(None);
        }
        if obj.is_array() {
            let len = obj.get(JsString::from("length"), context)?.to_number(context).unwrap_or(0.0)
                as usize;
            check_script_budget("js_value_to_serde_json_array", (len as u64).max(1))?;
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let elem = obj.get(i, context)?;
                let elem_json = js_value_to_serde_json(&elem, context, depth + 1)?
                    .unwrap_or(serde_json::Value::Null);
                out.push(elem_json);
            }
            return Ok(Some(serde_json::Value::Array(out)));
        }
        // Ordinary object or custom proxy: fall back to walking own enumerable properties
        let keys = obj.own_property_keys(context)?;
        check_script_budget("js_value_to_serde_json_object", (keys.len() as u64).max(1))?;
        let mut map = serde_json::Map::new();
        for key in keys {
            let PropertyKey::String(ref js_str) = key else {
                // Check numeric index keys on ordinary objects
                if let PropertyKey::Index(idx) = key {
                    let k_str = idx.get().to_string();
                    let prop_val = obj.get(idx.get(), context)?;
                    if let Some(jv) = js_value_to_serde_json(&prop_val, context, depth + 1)? {
                        map.insert(k_str, jv);
                    }
                }
                continue;
            };
            let k_str = js_str.to_std_string_escaped();
            if is_prototype_pollution_key(&k_str) {
                continue;
            }
            let prop_val = obj.get(js_str.clone(), context)?;
            if let Some(jv) = js_value_to_serde_json(&prop_val, context, depth + 1)? {
                map.insert(k_str, jv);
            }
        }
        return Ok(Some(serde_json::Value::Object(map)));
    }
    Ok(None)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn decode_raw_state_to_js(
    raw: String,
    parsed: Option<Arc<serde_json::Value>>,
    is_trusted: bool,
    context: &mut Context,
) -> JsResult<JsValue> {
    if let Some(arc_val) = parsed {
        if let Some(scalar) = scalar_json_to_js(&arc_val) {
            return Ok(scalar);
        }
        let view = AetherNativeView {
            payload: NativePayload::Json(arc_val),
            path: Vec::new(),
            is_trusted,
        };
        return create_native_view_proxy(view, context);
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(scalar) = scalar_json_to_js(&val) {
            return Ok(scalar);
        }
        let view = AetherNativeView {
            payload: NativePayload::Json(Arc::new(val)),
            path: Vec::new(),
            is_trusted,
        };
        return create_native_view_proxy(view, context);
    }
    Ok(JsValue::from(JsString::from(raw)))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_read_value(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_read_value", 1)?;
    let Some(key) = arg_string(args, 0, context)? else {
        return Ok(JsValue::undefined());
    };

    let state_entry = CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let state = guard.as_mut()?;
        state.touched_state = true;
        let is_mcp_guest = state.state_store.is_mcp_app_guest();
        let visible = visible_state_key(&key, state.is_trusted, is_mcp_guest)?;
        if let Some((raw, parsed)) = state.state_store.get_state_structured(&visible) {
            return Some((raw, parsed, state.is_trusted));
        }
        if !state.is_trusted && is_mcp_guest {
            return None;
        }
        if let Some(storage_key) = key.strip_prefix("storage.") {
            if !uses_invocation_storage(state) {
                return None;
            }
            let namespace = resolve_storage_namespace(state)?;
            let cache = state.layout_cache.as_ref()?;
            let raw = cache.db_get_item(namespace, storage_key.to_string())?;
            return Some((raw, None, state.is_trusted));
        }
        None
    });

    match state_entry {
        Some((raw, parsed, is_trusted)) => decode_raw_state_to_js(raw, parsed, is_trusted, context),
        None => Ok(JsValue::undefined()),
    }
}

/// The state text of the string `s` with its typed value.
#[cfg(feature = "boa_scripting")]
fn typed_string(s: String) -> (String, Option<Arc<serde_json::Value>>) {
    let typed = Arc::new(serde_json::Value::String(s.clone()));
    (s, Some(typed))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_write_value(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    ensure_mutable_invocation_mode("Aether.write")?;
    let Some(key) = arg_string(args, 0, context)? else {
        return Ok(JsValue::undefined());
    };
    let val = args.get(1).cloned().unwrap_or_default();
    if crate::auth_state::is_read_only_auth_state_key(&key)
        || crate::notifications_state::is_read_only_notifications_state_key(&key)
        || crate::mcp_apps::is_read_only_mcp_state_key(&key)
        || key == "_aether_loc_route"
        || key == "_aether_loc_epoch"
    {
        return Ok(val);
    }

    let (raw_str, parsed_arc): (String, Option<Arc<serde_json::Value>>) = if let Some(s) =
        val.as_string()
    {
        // Typed, so that text which spells JSON (`"0"`, `"true"`, `"[1,2]"`)
        // reads back as the string it is, as on the web.
        typed_string(s.to_std_string_escaped())
    } else if val.is_null_or_undefined() {
        ("null".to_string(), None)
    } else if let Some(b) = val.as_boolean() {
        (if b { "true" } else { "false" }.to_string(), None)
    } else if let Some(n) = val.as_number() {
        let s = if n.is_finite() {
            crate::ast_evaluator::js_number_to_string(n)
        } else {
            "null".to_string()
        };
        (s, None)
    } else if let Some(obj) = val.as_object() {
        if let Some(view) = extract_native_view(&obj) {
            if view.is_trusted && view.path.is_empty() {
                if let NativePayload::Json(ref root_arc) = view.payload {
                    let s = serde_json::to_string(root_arc.as_ref())
                        .unwrap_or_else(|_| "null".to_string());
                    (s, Some(Arc::clone(root_arc)))
                } else {
                    let jv = view.to_json_value();
                    let s = serde_json::to_string(&jv).unwrap_or_else(|_| "null".to_string());
                    (s, Some(Arc::new(jv)))
                }
            } else {
                let jv = view.to_json_value();
                match jv {
                    serde_json::Value::String(s) => typed_string(s),
                    serde_json::Value::Null => ("null".to_string(), None),
                    serde_json::Value::Bool(b) => {
                        (if b { "true" } else { "false" }.to_string(), None)
                    }
                    serde_json::Value::Number(n) => (n.to_string(), None),
                    other => {
                        let s =
                            serde_json::to_string(&other).unwrap_or_else(|_| "null".to_string());
                        (s, Some(Arc::new(other)))
                    }
                }
            }
        } else if let Some(jv) = js_value_to_serde_json(&val, context, 0)? {
            let s = serde_json::to_string(&jv).unwrap_or_else(|_| "null".to_string());
            let arc = match jv {
                serde_json::Value::Object(_) | serde_json::Value::Array(_) => Some(Arc::new(jv)),
                _ => None,
            };
            (s, arc)
        } else {
            let s = val.to_string(context)?.to_std_string_escaped();
            (s, None)
        }
    } else {
        let s = val.to_string(context)?.to_std_string_escaped();
        (s, None)
    };

    check_value_size("native_write_value", &raw_str)?;
    check_script_budget("native_write_value", byte_cost(&key, &raw_str))?;

    CURRENT_STATE.with(|cell| {
        if let Some(ref mut state) = *cell.borrow_mut() {
            state.touched_state = true;
            if !state.is_trusted {
                let is_mcp_guest = state.state_store.is_mcp_app_guest();
                if key.is_empty()
                    || key == "sys"
                    || key.starts_with("sys.")
                    || key.starts_with("_aether")
                    || key.starts_with("__aether")
                    || key == "mcp_apps"
                    || key.starts_with(crate::mcp_apps::MCP_APPS_STATE_PREFIX)
                    || key == "storage"
                    || key == "session"
                    || (!is_mcp_guest && key.starts_with("session."))
                {
                    return;
                }
                let safe_key = confine_state_key(key, false);
                if safe_key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
                    state.state_store.record_sandbox_key(safe_key.clone());
                }
                state.state_store.set_state_with_parsed(safe_key, raw_str, parsed_arc);
                return;
            }
            if let Some(storage_key) = key.strip_prefix("storage.") {
                if uses_invocation_storage(state) {
                    if let (Some(namespace), Some(cache)) =
                        (resolve_storage_namespace(state), state.layout_cache.as_ref())
                    {
                        if val.is_null_or_undefined() {
                            let _ = cache.db_remove_item(namespace, storage_key.to_string());
                        } else {
                            let _ = cache.db_set_item(
                                namespace,
                                storage_key.to_string(),
                                raw_str.clone(),
                                None,
                            );
                        }
                    }
                }
            }
            let safe_key = confine_state_key(key, state.is_trusted);
            state.state_store.set_state_with_parsed(safe_key.clone(), raw_str, parsed_arc);
            if val.is_null_or_undefined() && safe_key.starts_with("storage.") {
                state.state_store.sync_persistent_storage(&safe_key, None);
            }
        }
    });

    Ok(val)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_get_entity(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    check_script_budget("native_get_entity", 1)?;
    let first = arg_string(args, 0, context)?.unwrap_or_default();
    let second = arg_string(args, 1, context)?.unwrap_or_default();
    if first.is_empty() {
        return Ok(JsValue::undefined());
    }
    let key = if second.is_empty() {
        first
    } else {
        crate::entity_arena::EntityArena::format_key(&first, &second)
    };

    // The arena of the store the script runs for, clamped to the script's own
    // trust (fails closed when no script state is active).
    let Some((is_trusted, arena)) = CURRENT_STATE.with(|cell| {
        cell.borrow_mut().as_mut().map(|state| {
            state.touched_state = true;
            (state.is_trusted, state.state_store.entity_arena_handle_for_trust(state.is_trusted))
        })
    }) else {
        return Ok(JsValue::undefined());
    };
    if !is_trusted && is_untrusted_restricted_key(&key) {
        return Ok(JsValue::undefined());
    }

    let record_opt = arena.lock().read_recover().get_entity(&key).cloned();

    match record_opt {
        Some(record) => {
            let view = AetherNativeView {
                payload: NativePayload::Entity(Arc::new(record)),
                path: Vec::new(),
                is_trusted,
            };
            create_native_view_proxy(view, context)
        }
        None => Ok(JsValue::undefined()),
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn native_parse_json_view(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let raw = arg_string(args, 0, context)?.unwrap_or_default();
    check_script_budget("native_parse_json_view", (raw.len() as u64 / 64).max(1))?;
    let parsed = serde_json::from_str::<serde_json::Value>(&raw)
        .map_err(|e| JsNativeError::syntax().with_message(format!("JSON.parse failed: {}", e)))?;
    if let Some(scalar) = scalar_json_to_js(&parsed) {
        return Ok(scalar);
    }
    let is_trusted =
        CURRENT_STATE.with(|cell| cell.borrow().as_ref().map_or(false, |state| state.is_trusted));
    let view = AetherNativeView {
        payload: NativePayload::Json(Arc::new(parsed)),
        path: Vec::new(),
        is_trusted,
    };
    create_native_view_proxy(view, context)
}
