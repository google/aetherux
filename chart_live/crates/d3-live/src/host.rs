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

//! Standalone Boa `globalThis.__aether_host__` bindings backed by [`chart_live_accel`].

use std::cell::RefCell;
use std::future::Future;
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::{Duration, Instant};

use boa_engine::builtins::typed_array::TypedArrayKind;
use boa_engine::native_function::NativeFunction;
use boa_engine::object::builtins::{
    AlignedVec, JsArrayBuffer, JsTypedArray, JsUint8Array,
};
use boa_engine::object::ObjectInitializer;
use boa_engine::property::Attribute;
use boa_engine::{
    js_string, Context, JsError, JsNativeError, JsResult, JsString, JsValue, Script,
    Source,
};
use chart_live_accel::wire::{self, WireError};
use chart_live_accel::force::MAX_FORCE_TICKS;
use chart_live_accel::{point_in_path, point_in_svg_path, PathSeg, MAX_KERNEL_POINTS};

pub const INTERRUPT_CHECK_OPCODES: u32 = 10_000;
const MAX_EVAL_DEPTH: u32 = 4;

struct CallBudgetState {
    started: Instant,
    ceiling: Duration,
    work_units: u64,
    max_work_units: u64,
    eval_depth: u32,
    async_eval_active: bool,
    poisoned: bool,
}

thread_local! {
    static ACTIVE_BUDGET: RefCell<Option<CallBudgetState>> = const { RefCell::new(None) };
    static HOST_EPOCH: Instant = Instant::now();
}

pub struct BudgetGuard;

impl BudgetGuard {
    pub fn enter(ceiling: Duration, max_work_units: u64) -> Self {
        ACTIVE_BUDGET.with(|slot| {
            *slot.borrow_mut() = Some(CallBudgetState {
                started: Instant::now(),
                ceiling,
                work_units: 0,
                max_work_units,
                eval_depth: 0,
                async_eval_active: false,
                poisoned: false,
            });
        });
        Self
    }

    pub fn was_poisoned(&self) -> bool {
        ACTIVE_BUDGET.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.poisoned))
    }
}

impl Drop for BudgetGuard {
    fn drop(&mut self) {
        ACTIVE_BUDGET.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }
}

fn charge_units(units: u64) -> JsResult<()> {
    ACTIVE_BUDGET.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return Ok(());
        };
        state.work_units = state.work_units.saturating_add(units);
        if state.work_units > state.max_work_units {
            Err(JsNativeError::range()
                .with_message(format!(
                    "DL203: exceeded native kernel work budget ({})",
                    state.max_work_units
                ))
                .into())
        } else {
            Ok(())
        }
    })
}

fn js_type_err(msg: impl Into<String>) -> JsError {
    JsNativeError::typ().with_message(msg.into()).into()
}

fn js_range_err(msg: impl Into<String>) -> JsError {
    JsNativeError::range().with_message(msg.into()).into()
}

struct AsyncEvalGuard;

impl Drop for AsyncEvalGuard {
    fn drop(&mut self) {
        ACTIVE_BUDGET.with(|slot| {
            if let Some(s) = slot.borrow_mut().as_mut() {
                s.async_eval_active = false;
            }
        });
    }
}

/// Evaluates `source` with opcode preemption and wall-clock deadline.
///
/// Never nests two `evaluate_async_with_budget` futures on the same Boa
/// [`Context`]: if an outer budgeted async evaluation is already active on this
/// thread, evaluates synchronously inside the active outer VM frame.
pub fn eval_source_budgeted(
    context: &mut Context,
    source: &str,
    started: Instant,
    ceiling: Duration,
) -> Result<JsValue, (String, bool)> {
    let script = Script::parse(Source::from_bytes(source.as_bytes()), None, context)
        .map_err(|e| (e.to_string(), false))?;
    let already_in_async_eval = ACTIVE_BUDGET.with(|slot| {
        let mut guard = slot.borrow_mut();
        match guard.as_mut() {
            Some(s) if s.async_eval_active => true,
            Some(s) => {
                s.async_eval_active = true;
                false
            }
            None => false,
        }
    });
    if already_in_async_eval {
        return script.evaluate(context).map_err(|e| (e.to_string(), false));
    }
    let _async_guard = AsyncEvalGuard;
    let mut fut =
        std::pin::pin!(script.evaluate_async_with_budget(context, INTERRUPT_CHECK_OPCODES));
    let mut task_cx = TaskContext::from_waker(Waker::noop());
    loop {
        match Future::poll(fut.as_mut(), &mut task_cx) {
            Poll::Ready(Ok(v)) => return Ok(v),
            Poll::Ready(Err(e)) => return Err((e.to_string(), false)),
            Poll::Pending => {
                let elapsed = started.elapsed();
                if elapsed > ceiling {
                    return Err((
                        format!(
                            "DL204: script exceeded {} ms execution ceiling",
                            ceiling.as_millis()
                        ),
                        true,
                    ));
                }
            }
        }
    }
}

fn host_now(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::new(HOST_EPOCH.with(|e| e.elapsed().as_secs_f64() * 1000.0)))
}

fn host_log(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    charge_units(1)?;
    Ok(JsValue::undefined())
}

fn host_charge(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let u = args.first().map(|v| v.to_number(context)).transpose()?.unwrap_or(1.0);
    if u.is_finite() && u > 0.0 {
        charge_units(u.min(u64::MAX as f64) as u64)?;
    }
    Ok(JsValue::undefined())
}

fn host_measure_text(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    charge_units(1)?;
    let text = args
        .first()
        .map(|v| v.to_string(context))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let font_spec = args
        .get(1)
        .map(|v| v.to_string(context))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_else(|| "11px sans-serif".into());
    let font_px = font_spec
        .split_ascii_whitespace()
        .find_map(|tok| tok.trim_end_matches("px").parse::<f64>().ok())
        .unwrap_or(11.0);
    let mut units = 0.0_f64;
    for ch in text.chars() {
        units += if "il.,:;!|'` ".contains(ch) {
            0.30
        } else if "mwMW@%".contains(ch) {
            0.85
        } else if ch.is_ascii_uppercase() {
            0.68
        } else if (ch as u32) > 0x2E80 {
            1.0
        } else {
            0.56
        };
    }
    let width = units * font_px;
    Ok(ObjectInitializer::new(context)
        .property(js_string!("width"), JsValue::new(width), Attribute::all())
        .build()
        .into())
}

struct DepthDrop;
impl Drop for DepthDrop {
    fn drop(&mut self) {
        ACTIVE_BUDGET.with(|slot| {
            if let Some(s) = slot.borrow_mut().as_mut() {
                s.eval_depth = s.eval_depth.saturating_sub(1);
            }
        });
    }
}

fn host_eval_budgeted(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    charge_units(1)?;
    let src = args
        .first()
        .map(|v| v.to_string(context))
        .transpose()?
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default();
    let (started, ceiling) = ACTIVE_BUDGET.with(|slot| -> JsResult<(Instant, Duration)> {
        let mut guard = slot.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return Ok((Instant::now(), Duration::from_millis(200)));
        };
        if state.eval_depth >= MAX_EVAL_DEPTH {
            return Err(js_range_err("exceeded maximum evalBudgeted nesting depth"));
        }
        state.eval_depth += 1;
        Ok((state.started, state.ceiling))
    })?;
    let _drop = DepthDrop;
    match eval_source_budgeted(context, &src, started, ceiling) {
        Ok(val) => Ok(val),
        Err((msg, poisoned)) => {
            if poisoned {
                ACTIVE_BUDGET.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut() {
                        s.poisoned = true;
                    }
                });
            }
            Err(JsNativeError::eval().with_message(msg).into())
        }
    }
}

fn extract_f64_vec(val: &JsValue, max_len: usize, context: &mut Context) -> JsResult<Vec<f64>> {
    let Some(obj) = val.as_object() else {
        return Err(js_type_err("expected array or TypedArray"));
    };
    if let Ok(ta) = JsTypedArray::from_object(obj.clone()) {
        let kind = ta.kind();
        let offset = ta.byte_offset(context)?;
        let byte_len = ta.byte_length(context)?;
        if let Some(buf_obj) = ta.buffer(context)?.as_object() {
            if let Ok(ab) = JsArrayBuffer::from_object(buf_obj) {
                if let Some(slice) = ab.data() {
                    let end = offset.saturating_add(byte_len).min(slice.len());
                    let raw = &slice[offset.min(end)..end];
                    if kind == Some(TypedArrayKind::Float64) {
                        let n = raw.len() / 8;
                        if n > max_len {
                            return Err(js_range_err("TypedArray exceeds limit"));
                        }
                        let mut out = Vec::with_capacity(n);
                        for c in raw.chunks_exact(8) {
                            let mut b = [0u8; 8];
                            b.copy_from_slice(c);
                            out.push(f64::from_ne_bytes(b));
                        }
                        return Ok(out);
                    }
                    if kind == Some(TypedArrayKind::Float32) {
                        let n = raw.len() / 4;
                        if n > max_len {
                            return Err(js_range_err("TypedArray exceeds limit"));
                        }
                        let mut out = Vec::with_capacity(n);
                        for c in raw.chunks_exact(4) {
                            let mut b = [0u8; 4];
                            b.copy_from_slice(c);
                            out.push(f64::from(f32::from_ne_bytes(b)));
                        }
                        return Ok(out);
                    }
                }
            }
        }
    }
    let len = obj.get(js_string!("length"), context)?.to_number(context)? as usize;
    if len > max_len {
        return Err(js_range_err("array exceeds limit"));
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push(obj.get(i, context)?.to_number(context)?);
    }
    Ok(out)
}

fn host_point_in_path(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let first = args.first().ok_or_else(|| js_type_err("pointInPath requires path"))?;
    let x = args.get(1).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
    let y = args.get(2).map(|v| v.to_number(context)).transpose()?.unwrap_or(f64::NAN);
    let evenodd = args
        .get(3)
        .and_then(|v| v.as_string())
        .is_some_and(|s| s.to_std_string_escaped().eq_ignore_ascii_case("evenodd"));
    if let Some(s) = first.as_string() {
        let d = s.to_std_string_escaped();
        charge_units((d.len() as u64 / 16).max(1))?;
        return Ok(JsValue::new(point_in_svg_path(&d, x, y, evenodd)));
    }
    let coords = extract_f64_vec(first, MAX_KERNEL_POINTS * 2, context)?;
    charge_units((coords.len() as u64 / 4).max(1))?;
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

/// The bytes a typed array (or `ArrayBuffer`) views.
fn typed_bytes(val: &JsValue, what: &str, context: &mut Context) -> JsResult<Vec<u8>> {
    let obj = val.as_object().ok_or_else(|| js_type_err(format!("{what}: expected a typed array")))?;
    if let Ok(ta) = JsTypedArray::from_object(obj.clone()) {
        let offset = ta.byte_offset(context)?;
        let len = ta.byte_length(context)?;
        if let Some(ab) = ta.buffer(context)?.as_object().and_then(|b| JsArrayBuffer::from_object(b).ok()) {
            if let Some(data) = ab.data() {
                let end = offset.saturating_add(len).min(data.len());
                return Ok(data[offset.min(end)..end].to_vec());
            }
        }
        return Err(js_type_err(format!("{what}: detached buffer")));
    }
    if let Ok(ab) = JsArrayBuffer::from_object(obj) {
        if let Some(data) = ab.data() {
            return Ok(data.to_vec());
        }
    }
    Err(js_type_err(format!("{what}: expected a typed array")))
}

fn u8_result(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    let mut aligned = AlignedVec::with_capacity(64, bytes.len());
    aligned.extend_from_slice(bytes);
    let buf = JsArrayBuffer::from_byte_block(aligned, context)?;
    Ok(JsUint8Array::from_array_buffer(buf, context)?.into())
}

fn wire_err(e: WireError) -> JsError {
    match e {
        WireError::TooLarge(m) => js_range_err(m),
        WireError::InvalidArgument(m) => js_type_err(m),
    }
}

fn num_arg(args: &[JsValue], i: usize, context: &mut Context) -> JsResult<f64> {
    args.get(i).map(|v| v.to_number(context)).transpose().map(|v| v.unwrap_or(f64::NAN))
}

/// `__d3_live_delaunay__(coords: Float64Array) -> Uint8Array` (`chart_live_accel::wire`).
fn kernel_delaunay(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let coords = typed_bytes(args.first().unwrap_or(&JsValue::undefined()), "delaunay", context)?;
    let n = (coords.len() / 16).max(1) as u64;
    charge_units(n * u64::from((64 - n.leading_zeros()).max(1)))?;
    let out = wire::delaunay_wire(&coords).map_err(wire_err)?;
    u8_result(&out, context)
}

/// `__d3_live_contours__(values, width, height, thresholds) -> Uint8Array` (`chart_live_accel::wire`).
fn kernel_contours(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let values = typed_bytes(args.first().unwrap_or(&JsValue::undefined()), "contours", context)?;
    let width = num_arg(args, 1, context)?;
    let height = num_arg(args, 2, context)?;
    let thresholds = typed_bytes(args.get(3).unwrap_or(&JsValue::undefined()), "contours", context)?;
    let cells = if width.is_finite() && height.is_finite() { (width * height).max(1.0) } else { 1.0 };
    let work = cells * (thresholds.len() / 8).max(1) as f64;
    charge_units(work.min(u64::MAX as f64) as u64)?;
    let out = wire::contours_wire(&values, width, height, &thresholds).map_err(wire_err)?;
    u8_result(&out, context)
}

/// `__d3_live_force__(nodes, config) -> Uint8Array`: bit-exact `d3-force` ticks
/// (`chart_live_accel::wire::force_wire`).
fn kernel_force(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let nodes = typed_bytes(args.first().unwrap_or(&JsValue::undefined()), "force", context)?;
    let config = typed_bytes(args.get(1).unwrap_or(&JsValue::undefined()), "force", context)?;
    let n = (nodes.len() / (8 * wire::FORCE_NODE_STRIDE)).max(1) as u64;
    let ticks = config
        .get(8..16)
        .map(|b| f64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .filter(|t| t.is_finite() && *t >= 1.0)
        .unwrap_or(1.0)
        .min(f64::from(MAX_FORCE_TICKS)) as u64;
    // Per tick: a quadtree pass per node plus every cached per-node / per-link value.
    let per_tick = n * u64::from((64 - n.leading_zeros()).max(1)) + config.len() as u64 / 8;
    charge_units(ticks.saturating_mul(per_tick))?;
    let out = wire::force_wire(&nodes, &config).map_err(wire_err)?;
    u8_result(&out, context)
}

pub fn install_standalone_host(context: &mut Context) -> Result<(), String> {
    let host = ObjectInitializer::new(context)
        .property(js_string!("version"), JsValue::new(1), Attribute::READONLY)
        .function(NativeFunction::from_fn_ptr(host_now), js_string!("now"), 0)
        .function(NativeFunction::from_fn_ptr(host_log), js_string!("log"), 2)
        .function(NativeFunction::from_fn_ptr(host_charge), js_string!("charge"), 1)
        .function(NativeFunction::from_fn_ptr(host_measure_text), js_string!("measureText"), 2)
        .function(NativeFunction::from_fn_ptr(host_eval_budgeted), js_string!("evalBudgeted"), 1)
        .function(NativeFunction::from_fn_ptr(host_point_in_path), js_string!("pointInPath"), 4)
        .build();
    context
        .register_global_property(js_string!("__aether_host__"), host, Attribute::CONFIGURABLE)
        .map_err(|e| format!("failed to install __aether_host__: {e}"))?;
    // The same native kernels Aether apps bind through the `d3-kernels` extension.
    for (name, length, body) in [
        (wire::DELAUNAY_GLOBAL, 1, kernel_delaunay as fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>),
        (wire::CONTOURS_GLOBAL, 4, kernel_contours),
        (wire::FORCE_GLOBAL, 2, kernel_force),
    ] {
        context
            .register_global_builtin_callable(
                JsString::from(name),
                length,
                NativeFunction::from_fn_ptr(body),
            )
            .map_err(|e| format!("failed to install {name}: {e}"))?;
    }
    Ok(())
}
