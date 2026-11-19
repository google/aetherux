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

//! Boa host bindings for retained-scene lowering (`lowerScene`) and the
//! generic 2D kernels (`pointInPath`, `delaunay`, `contours`, `forceStep`,
//! `applyAttrs`) exposed on `globalThis.__aether_host__`.

use std::cell::RefCell;
use std::collections::HashMap;

use boa_engine::builtins::typed_array::TypedArrayKind;
use boa_engine::object::builtins::{
    AlignedVec, JsArray, JsArrayBuffer, JsFloat64Array, JsTypedArray, JsUint32Array, JsUint8Array,
};
use boa_engine::object::ObjectInitializer;
use boa_engine::property::Attribute;
use boa_engine::{js_string, Context, JsNativeError, JsObject, JsResult, JsString, JsValue};

use crate::canvas2d::{
    parse_css_color_argb, BulkAttrColumn, LoweredSceneReport, RetainedSvgScene, SceneBudget,
};
use crate::kernels_2d::{
    contours, delaunay, force_step, point_in_path, point_in_svg_path, ForceOptions, PathSeg,
    FORCE_LINK_STRIDE, FORCE_NODE_STRIDE, MAX_CONTOUR_CELLS, MAX_KERNEL_POINTS,
};

const MAX_SCENES_PER_MODULE: usize = 64;

thread_local! {
    static RETAINED_SCENES: RefCell<HashMap<(String, String), RetainedSvgScene>> =
        RefCell::new(HashMap::new());
}

pub(super) fn clear_module_scenes(module: &str) {
    RETAINED_SCENES.with(|m| m.borrow_mut().retain(|(owner, _), _| owner != module));
}

pub(super) fn clear_all_scenes() {
    RETAINED_SCENES.with(|m| m.borrow_mut().clear());
}

fn active_module_name() -> String {
    super::worker::active_module()
}

fn charge_work(units: u64) -> JsResult<()> {
    super::worker::charge(units)
}

fn js_range_err(msg: impl Into<String>) -> boa_engine::JsError {
    JsNativeError::range().with_message(msg.into()).into()
}

fn js_type_err(msg: impl Into<String>) -> boa_engine::JsError {
    JsNativeError::typ().with_message(msg.into()).into()
}

fn make_u8_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    let mut aligned = AlignedVec::with_capacity(64, bytes.len());
    aligned.extend_from_slice(bytes);
    let buf = JsArrayBuffer::from_byte_block(aligned, context)?;
    Ok(JsUint8Array::from_array_buffer(buf, context)?.into())
}

fn make_u32_array(vals: &[u32], context: &mut Context) -> JsResult<JsValue> {
    let mut aligned = AlignedVec::with_capacity(64, vals.len() * 4);
    for &v in vals {
        aligned.extend_from_slice(&v.to_ne_bytes());
    }
    let buf = JsArrayBuffer::from_byte_block(aligned, context)?;
    Ok(JsUint32Array::from_array_buffer(buf, context)?.into())
}

fn make_f64_array(vals: &[f64], context: &mut Context) -> JsResult<JsValue> {
    let mut aligned = AlignedVec::with_capacity(64, vals.len() * 8);
    for &v in vals {
        aligned.extend_from_slice(&v.to_ne_bytes());
    }
    let buf = JsArrayBuffer::from_byte_block(aligned, context)?;
    Ok(JsFloat64Array::from_array_buffer(buf, context)?.into())
}

/// Reads a `Vec<f64>` from a `Float64Array`, `Float32Array`, or JS `Array`.
fn extract_f64_vec(val: &JsValue, max_len: usize, context: &mut Context) -> JsResult<Vec<f64>> {
    let Some(obj) = val.as_object() else {
        return Err(js_type_err("expected an array or TypedArray of numbers"));
    };
    if let Ok(ta) = JsTypedArray::from_object(obj.clone()) {
        let kind = ta.kind();
        let offset = ta.byte_offset(context)?;
        let byte_len = ta.byte_length(context)?;
        let Some(buf_obj) = ta.buffer(context)?.as_object() else {
            return Ok(Vec::new());
        };
        let Ok(ab) = JsArrayBuffer::from_object(buf_obj) else {
            return Ok(Vec::new());
        };
        let Some(slice) = ab.data() else {
            return Ok(Vec::new());
        };
        let end = offset.saturating_add(byte_len).min(slice.len());
        let raw = &slice[offset.min(end)..end];
        match kind {
            Some(TypedArrayKind::Float64) => {
                let n = raw.len() / 8;
                if n > max_len {
                    return Err(js_range_err(format!("array length {n} exceeds limit {max_len}")));
                }
                let mut out = Vec::with_capacity(n);
                for c in raw.chunks_exact(8) {
                    let mut b = [0u8; 8];
                    b.copy_from_slice(c);
                    out.push(f64::from_ne_bytes(b));
                }
                return Ok(out);
            }
            Some(TypedArrayKind::Float32) => {
                let n = raw.len() / 4;
                if n > max_len {
                    return Err(js_range_err(format!("array length {n} exceeds limit {max_len}")));
                }
                let mut out = Vec::with_capacity(n);
                for c in raw.chunks_exact(4) {
                    let mut b = [0u8; 4];
                    b.copy_from_slice(c);
                    out.push(f64::from(f32::from_ne_bytes(b)));
                }
                return Ok(out);
            }
            _ => {}
        }
    }
    let len = obj.get(js_string!("length"), context)?.to_number(context)? as usize;
    if len > max_len {
        return Err(js_range_err(format!("array length {len} exceeds limit {max_len}")));
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push(obj.get(i, context)?.to_number(context)?);
    }
    Ok(out)
}

fn obj_opt_f64(obj: &JsObject, key: &str, context: &mut Context) -> JsResult<Option<f64>> {
    let v = obj.get(JsString::from(key), context)?;
    if v.is_null_or_undefined() {
        Ok(None)
    } else {
        Ok(Some(v.to_number(context)?))
    }
}

fn obj_opt_str(obj: &JsObject, key: &str, context: &mut Context) -> JsResult<Option<String>> {
    let v = obj.get(JsString::from(key), context)?;
    if v.is_null_or_undefined() {
        Ok(None)
    } else {
        Ok(Some(v.to_string(context)?.to_std_string_escaped()))
    }
}

fn report_to_js(report: LoweredSceneReport, context: &mut Context) -> JsResult<JsValue> {
    let bytes = make_u8_array(&report.bytes, context)?;
    Ok(ObjectInitializer::new(context)
        .property(js_string!("bytes"), bytes, Attribute::all())
        .property(js_string!("chunks"), JsValue::new(report.chunks as u32), Attribute::all())
        .property(
            js_string!("reencodedChunks"),
            JsValue::new(report.reencoded_chunks as u32),
            Attribute::all(),
        )
        .property(js_string!("cost"), JsValue::new(report.cost as f64), Attribute::all())
        .property(js_string!("truncated"), JsValue::new(report.truncated), Attribute::all())
        .build()
        .into())
}

/// `__aether_host__.lowerScene(spec)`
pub(super) fn host_lower_scene(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    charge_work(4)?;
    let first = args.first().ok_or_else(|| js_type_err("lowerScene requires a scene spec"))?;
    let json_val: serde_json::Value = if let Some(s) = first.as_string() {
        serde_json::from_str(&s.to_std_string_escaped())
            .map_err(|e| js_type_err(format!("lowerScene JSON: {e}")))?
    } else {
        first.to_json(context)?.ok_or_else(|| js_type_err("lowerScene: invalid scene object"))?
    };
    let obj = json_val.as_object().ok_or_else(|| js_type_err("lowerScene: expected object"))?;
    let module = active_module_name();
    let scene_id =
        obj.get("sceneId").and_then(serde_json::Value::as_str).unwrap_or("default").to_string();

    if obj.get("drop").and_then(serde_json::Value::as_bool) == Some(true) {
        RETAINED_SCENES.with(|m| {
            m.borrow_mut().remove(&(module, scene_id));
        });
        return Ok(JsValue::new(true));
    }

    let width = obj.get("width").and_then(serde_json::Value::as_f64).map(|v| v as f32);
    let height = obj.get("height").and_then(serde_json::Value::as_f64).map(|v| v as f32);
    let trusted = obj.get("trusted").and_then(serde_json::Value::as_bool).unwrap_or(true);
    let current_color = match obj.get("currentColor") {
        Some(serde_json::Value::Number(n)) => n.as_u64().map(|v| v as u32),
        Some(serde_json::Value::String(s)) => parse_css_color_argb(s),
        _ => None,
    };

    if let Some(tree) = obj.get("tree") {
        let (scene, report) = RetainedSvgScene::from_json(
            tree,
            width.unwrap_or(300.0),
            height.unwrap_or(150.0),
            current_color.unwrap_or(0xFF00_0000),
            SceneBudget::for_route(trusted),
        )
        .map_err(js_range_err)?;
        charge_work(report.cost.max(1))?;
        RETAINED_SCENES.with(|m| {
            let mut map = m.borrow_mut();
            let key = (module.clone(), scene_id);
            if !map.contains_key(&key) {
                let count = map.keys().filter(|(owner, _)| owner == &module).count();
                if count >= MAX_SCENES_PER_MODULE {
                    if let Some(evict) = map.keys().find(|(owner, _)| owner == &module).cloned() {
                        map.remove(&evict);
                    }
                }
            }
            map.insert(key, scene);
        });
        return report_to_js(report, context);
    }

    let patches =
        obj.get("patches").and_then(serde_json::Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let report = RETAINED_SCENES.with(|m| -> Result<LoweredSceneReport, String> {
        let mut map = m.borrow_mut();
        let scene = map.get_mut(&(module, scene_id.clone())).ok_or_else(|| {
            format!("lowerScene: unknown sceneId {scene_id:?}; pass 'tree' first")
        })?;
        let vp_reencoded = scene.set_viewport(width, height, current_color);
        if patches.is_empty() {
            Ok(scene.report(vp_reencoded))
        } else {
            let mut r = scene.apply_patches(patches)?;
            r.reencoded_chunks = r.reencoded_chunks.max(vp_reencoded);
            Ok(r)
        }
    });
    let report = report.map_err(js_range_err)?;
    charge_work((patches.len() as u64 + report.reencoded_chunks as u64 * 16).max(1))?;
    report_to_js(report, context)
}

/// `__aether_host__.pointInPath(pathOrCoords, x, y, fillRule?)`
pub(super) fn host_point_in_path(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let first = args.first().ok_or_else(|| js_type_err("pointInPath requires a path"))?;
    let x = args.get(1).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
    let y = args.get(2).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
    let evenodd = args
        .get(3)
        .and_then(|v| v.as_string())
        .is_some_and(|s| s.to_std_string_escaped().eq_ignore_ascii_case("evenodd"));
    if let Some(d_str) = first.as_string() {
        let d = d_str.to_std_string_escaped();
        charge_work((d.len() as u64 / 16).max(1))?;
        return Ok(JsValue::new(point_in_svg_path(&d, x, y, evenodd)));
    }
    let coords = extract_f64_vec(first, MAX_KERNEL_POINTS * 2, context)?;
    charge_work((coords.len() as u64 / 4).max(1))?;
    if coords.len() < 4 || coords.len() % 2 != 0 {
        return Ok(JsValue::new(false));
    }
    let mut segs = Vec::with_capacity(coords.len() / 2 + 1);
    segs.push(PathSeg::MoveTo(coords[0], coords[1]));
    for pair in coords[2..].chunks_exact(2) {
        segs.push(PathSeg::LineTo(pair[0], pair[1]));
    }
    segs.push(PathSeg::ClosePath);
    Ok(JsValue::new(point_in_path(&segs, x, y, evenodd)))
}

/// `__aether_host__.delaunay(coords)`
pub(super) fn host_delaunay(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let first = args.first().ok_or_else(|| js_type_err("delaunay requires coordinates"))?;
    let coords = extract_f64_vec(first, MAX_KERNEL_POINTS * 2, context)?;
    let n = (coords.len() / 2).max(1) as u64;
    let log_n = (64 - n.leading_zeros()).max(1) as u64;
    charge_work(n.saturating_mul(log_n))?;
    let res = delaunay(&coords).map_err(js_range_err)?;
    let tris = make_u32_array(&res.triangles, context)?;
    let hull = make_u32_array(&res.hull, context)?;
    Ok(ObjectInitializer::new(context)
        .property(js_string!("triangles"), tris, Attribute::all())
        .property(js_string!("hull"), hull, Attribute::all())
        .build()
        .into())
}

/// `__aether_host__.contours(values, width, height, thresholds)`
pub(super) fn host_contours(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let vals_arg = args.first().ok_or_else(|| js_type_err("contours requires values"))?;
    let width = args.get(1).map(|v| v.to_number(context)).transpose()?.unwrap_or(0.0) as usize;
    let height = args.get(2).map(|v| v.to_number(context)).transpose()?.unwrap_or(0.0) as usize;
    let thresh_arg = args.get(3).ok_or_else(|| js_type_err("contours requires thresholds"))?;
    let values = extract_f64_vec(vals_arg, MAX_CONTOUR_CELLS, context)?;
    let thresholds = extract_f64_vec(thresh_arg, 1024, context)?;
    let work = (width as u64)
        .saturating_mul(height as u64)
        .saturating_mul((thresholds.len() as u64).max(1));
    charge_work(work.max(1))?;
    let bands = contours(&values, width, height, &thresholds).map_err(js_range_err)?;
    let out_arr = JsArray::new(context);
    for band in bands {
        let polys = JsArray::new(context);
        for poly in band.coordinates {
            let rings = JsArray::new(context);
            for ring in poly {
                let pts = JsArray::new(context);
                for pt in ring {
                    let pair =
                        JsArray::from_iter([JsValue::new(pt[0]), JsValue::new(pt[1])], context);
                    pts.push(pair, context)?;
                }
                rings.push(pts, context)?;
            }
            polys.push(rings, context)?;
        }
        let item = ObjectInitializer::new(context)
            .property(js_string!("value"), JsValue::new(band.value), Attribute::all())
            .property(js_string!("coordinates"), polys, Attribute::all())
            .build();
        out_arr.push(item, context)?;
    }
    Ok(out_arr.into())
}

/// `__aether_host__.forceStep(nodes, links?, options?)`
pub(super) fn host_force_step(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let nodes_arg = args.first().ok_or_else(|| js_type_err("forceStep requires nodes"))?;
    let mut nodes = extract_f64_vec(nodes_arg, MAX_KERNEL_POINTS * FORCE_NODE_STRIDE, context)?;
    let links = match args.get(1) {
        Some(v) if !v.is_null_or_undefined() => {
            extract_f64_vec(v, MAX_KERNEL_POINTS * 4 * FORCE_LINK_STRIDE, context)?
        }
        _ => Vec::new(),
    };
    let mut opts = ForceOptions::default();
    if let Some(opt_obj) = args.get(2).and_then(JsValue::as_object) {
        if let Some(v) = obj_opt_f64(&opt_obj, "alpha", context)? {
            opts.alpha = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "alphaMin", context)? {
            opts.alpha_min = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "alphaDecay", context)? {
            opts.alpha_decay = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "alphaTarget", context)? {
            opts.alpha_target = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "velocityDecay", context)? {
            opts.velocity_decay = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "chargeStrength", context)? {
            opts.charge_strength = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "theta", context)? {
            opts.theta = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "distanceMin", context)? {
            opts.distance_min = v;
        }
        if let Some(v) = obj_opt_f64(&opt_obj, "distanceMax", context)? {
            opts.distance_max = v;
        }
        if let (Some(cx), Some(cy)) =
            (obj_opt_f64(&opt_obj, "centerX", context)?, obj_opt_f64(&opt_obj, "centerY", context)?)
        {
            opts.center = Some((cx, cy));
        }
        if let Some(px) = obj_opt_f64(&opt_obj, "posX", context)? {
            let sx = obj_opt_f64(&opt_obj, "posStrengthX", context)?.unwrap_or(0.1);
            opts.pos_x = Some((px, sx));
        }
        if let Some(py) = obj_opt_f64(&opt_obj, "posY", context)? {
            let sy = obj_opt_f64(&opt_obj, "posStrengthY", context)?.unwrap_or(0.1);
            opts.pos_y = Some((py, sy));
        }
        if let Some(r) = obj_opt_f64(&opt_obj, "collideRadius", context)? {
            opts.collide_radius = r;
        }
        if let Some(s) = obj_opt_f64(&opt_obj, "collideStrength", context)? {
            opts.collide_strength = s;
        }
        if let Some(t) = obj_opt_f64(&opt_obj, "ticks", context)? {
            if t.is_finite() && t >= 1.0 {
                opts.ticks = (t as u32).min(crate::kernels_2d::MAX_FORCE_TICKS);
            }
        }
    }
    let n = (nodes.len() / FORCE_NODE_STRIDE).max(1) as u64;
    let log_n = (64 - n.leading_zeros()).max(1) as u64;
    let link_n = (links.len() / FORCE_LINK_STRIDE) as u64;
    let work = (opts.ticks as u64).saturating_mul(n.saturating_mul(log_n).saturating_add(link_n));
    charge_work(work.max(1))?;

    let alpha = force_step(&mut nodes, &links, &opts).map_err(js_range_err)?;
    let out_nodes = make_f64_array(&nodes, context)?;
    Ok(ObjectInitializer::new(context)
        .property(js_string!("nodes"), out_nodes, Attribute::all())
        .property(js_string!("alpha"), JsValue::new(alpha), Attribute::all())
        .build()
        .into())
}

/// `__aether_host__.applyAttrs(spec)`
pub(super) fn host_apply_attrs(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let spec_obj = args
        .first()
        .and_then(JsValue::as_object)
        .ok_or_else(|| js_type_err("applyAttrs requires a spec object"))?;
    let count = obj_opt_f64(&spec_obj, "count", context)?.unwrap_or(0.0).max(0.0) as usize;
    if count > MAX_KERNEL_POINTS {
        return Err(js_range_err(format!("applyAttrs: count {count} exceeds {MAX_KERNEL_POINTS}")));
    }
    let id_prefix = obj_opt_str(&spec_obj, "idPrefix", context)?;
    let scene_id = obj_opt_str(&spec_obj, "sceneId", context)?;
    let digits = obj_opt_f64(&spec_obj, "digits", context)?.map(|d| (d.max(0.0) as u8).min(9));

    let ids: Option<Vec<String>> = {
        let v = spec_obj.get(js_string!("ids"), context)?;
        if let Some(arr) = v.as_object() {
            let len = (arr.get(js_string!("length"), context)?.to_number(context)? as usize)
                .min(MAX_KERNEL_POINTS);
            let mut list = Vec::with_capacity(len);
            for i in 0..len {
                list.push(arr.get(i, context)?.to_string(context)?.to_std_string_escaped());
            }
            Some(list)
        } else {
            None
        }
    };

    let attrs_obj = spec_obj
        .get(js_string!("attrs"), context)?
        .as_object()
        .ok_or_else(|| js_type_err("applyAttrs: 'attrs' object is required"))?;
    let keys = attrs_obj.own_property_keys(context)?;
    let mut columns: Vec<(String, BulkAttrColumn)> = Vec::with_capacity(keys.len());
    for k in keys {
        let key_str = k.to_string();
        let val = attrs_obj.get(k, context)?;
        if let Some(n) = val.as_number() {
            columns.push((key_str, BulkAttrColumn::ScalarNumber(n)));
        } else if let Some(s) = val.as_string() {
            columns.push((key_str, BulkAttrColumn::ScalarString(s.to_std_string_escaped())));
        } else if let Some(obj) = val.as_object() {
            if JsTypedArray::from_object(obj.clone()).is_ok() {
                let nums = extract_f64_vec(&val, MAX_KERNEL_POINTS, context)?;
                columns.push((key_str, BulkAttrColumn::Numbers { values: nums, digits }));
            } else {
                let len = (obj.get(js_string!("length"), context)?.to_number(context)? as usize)
                    .min(MAX_KERNEL_POINTS);
                let first_elem =
                    if len > 0 { obj.get(0usize, context)? } else { JsValue::undefined() };
                if first_elem.as_number().is_some() {
                    let nums = extract_f64_vec(&val, MAX_KERNEL_POINTS, context)?;
                    columns.push((key_str, BulkAttrColumn::Numbers { values: nums, digits }));
                } else {
                    let mut strs = Vec::with_capacity(len);
                    for i in 0..len {
                        strs.push(obj.get(i, context)?.to_string(context)?.to_std_string_escaped());
                    }
                    columns.push((key_str, BulkAttrColumn::Strings(strs)));
                }
            }
        }
    }

    let work = (count as u64).saturating_mul((columns.len() as u64).max(1));
    charge_work(work.max(1))?;

    if let Some(sid) = scene_id {
        let module = active_module_name();
        let report = RETAINED_SCENES.with(|m| {
            let mut map = m.borrow_mut();
            let scene = map
                .get_mut(&(module, sid.clone()))
                .ok_or_else(|| format!("applyAttrs: unknown sceneId {sid:?}"))?;
            scene.apply_bulk_attrs(count, id_prefix.as_deref(), ids.as_deref(), &columns)
        });
        return report_to_js(report.map_err(js_range_err)?, context);
    }

    // Without `sceneId`, return a JSON patch string / parsed array of `{id, attrs}`.
    let mut patches = Vec::with_capacity(count);
    for row in 0..count {
        let id = if let Some(ref list) = ids {
            let Some(s) = list.get(row) else { break };
            s.clone()
        } else {
            format!("{}{row}", id_prefix.as_deref().unwrap_or(""))
        };
        let mut map = serde_json::Map::with_capacity(columns.len());
        for (attr, col) in &columns {
            match col {
                BulkAttrColumn::ScalarNumber(n) => {
                    if let Some(num) = serde_json::Number::from_f64(*n) {
                        map.insert(attr.clone(), serde_json::Value::Number(num));
                    }
                }
                BulkAttrColumn::ScalarString(s) => {
                    map.insert(attr.clone(), serde_json::Value::String(s.clone()));
                }
                BulkAttrColumn::Numbers { values, digits } => {
                    if let Some(&v) = values.get(row) {
                        let rounded = match digits {
                            Some(d) => {
                                let f = 10_f64.powi(i32::from(*d));
                                (v * f).round() / f
                            }
                            None => v,
                        };
                        if let Some(num) = serde_json::Number::from_f64(rounded) {
                            map.insert(attr.clone(), serde_json::Value::Number(num));
                        }
                    }
                }
                BulkAttrColumn::Strings(values) => {
                    if let Some(s) = values.get(row) {
                        map.insert(attr.clone(), serde_json::Value::String(s.clone()));
                    }
                }
            }
        }
        patches.push(serde_json::json!({ "id": id, "attrs": map }));
    }
    JsValue::from_json(&serde_json::Value::Array(patches), context)
}
