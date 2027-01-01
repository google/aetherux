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

//! Boa 0.21 host running `busy_game.js` + `game_runtime.js` on the dedicated benchmark thread.

use crate::sim_bridge::{self, BUSY_GAME_JS, GAME_RUNTIME_JS};
use crate::ScriptHost;
use boa_engine::object::builtins::{
    AlignedVec, JsArrayBuffer, JsFloat32Array, JsFloat64Array, JsTypedArray, JsUint8Array,
};
use boa_engine::{Context, JsObject, JsResult, JsString, JsValue, NativeFunction, Source};

fn num(args: &[JsValue], i: usize) -> f64 {
    args.get(i).and_then(JsValue::as_number).unwrap_or(0.0)
}

fn make_buf(bytes: &[u8], ctx: &mut Context) -> JsResult<JsArrayBuffer> {
    let mut v = AlignedVec::with_capacity(64, bytes.len());
    v.extend_from_slice(bytes);
    JsArrayBuffer::from_byte_block(v, ctx)
}

fn f64_array(data: &[f64], ctx: &mut Context) -> JsResult<JsValue> {
    let bytes: Vec<u8> = data.iter().flat_map(|n| n.to_ne_bytes()).collect();
    Ok(JsFloat64Array::from_array_buffer(make_buf(&bytes, ctx)?, ctx)?.into())
}

fn f32_array(data: &[f32], ctx: &mut Context) -> JsResult<JsValue> {
    let bytes: Vec<u8> = data.iter().flat_map(|n| n.to_ne_bytes()).collect();
    Ok(JsFloat32Array::from_array_buffer(make_buf(&bytes, ctx)?, ctx)?.into())
}

fn read_f64_view(val: &JsValue, ctx: &mut Context) -> Vec<f64> {
    let obj = val.as_object().expect("expected typed array").clone();
    let ta = JsTypedArray::from_object(obj).expect("expected typed array");
    let offset = ta.byte_offset(ctx).unwrap_or(0);
    let len = ta.byte_length(ctx).unwrap_or(0);
    let buf_obj = ta.buffer(ctx).unwrap().as_object().unwrap().clone();
    let buf = JsArrayBuffer::from_object(buf_obj).unwrap();
    let guard = buf.data();
    let data = guard.as_deref().unwrap_or(&[]);
    data[offset..offset + len]
        .chunks_exact(8)
        .map(|chunk| f64::from_ne_bytes(chunk.try_into().unwrap()))
        .collect()
}

fn read_u8_view(val: &JsValue, ctx: &mut Context) -> Vec<u8> {
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let Ok(ta) = JsTypedArray::from_object(obj.clone()) else {
        return Vec::new();
    };
    let offset = ta.byte_offset(ctx).unwrap_or(0);
    let len = ta.byte_length(ctx).unwrap_or(0);
    let buf_obj = ta.buffer(ctx).unwrap().as_object().unwrap().clone();
    let buf = JsArrayBuffer::from_object(buf_obj).unwrap();
    let guard = buf.data();
    let data = guard.as_deref().unwrap_or(&[]);
    data[offset..offset + len].to_vec()
}

fn sim_create(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let json = args[0].to_string(ctx)?.to_std_string_escaped();
    Ok(JsValue::from(sim_bridge::create(&json) as f64))
}

fn sim_advance(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(sim_bridge::advance(
        num(args, 0) as i64,
        num(args, 1),
        num(args, 2) as u32,
    )))
}

fn sim_tick(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let handle = num(args, 0) as i64;
    let req = read_f64_view(&args[1], ctx);
    let out = sim_bridge::tick_compact(handle, &req);
    f64_array(&out, ctx)
}

fn sim_pose(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    f32_array(&sim_bridge::poses(num(args, 0) as i64), ctx)
}

fn sim_frame(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let handle = num(args, 0) as i64;
    let cam = read_f64_view(&args[1], ctx);
    let text = args[2].to_string(ctx)?.to_std_string_escaped();
    let packed = sim_bridge::pack_frame(handle, &cam, text.as_bytes());
    Ok(JsUint8Array::from_array_buffer(make_buf(&packed, ctx)?, ctx)?.into())
}

fn sim_random(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let v = sim_bridge::random_batch(num(args, 0) as i64, num(args, 1).max(0.0) as usize);
    f64_array(&v, ctx)
}

fn sim_math(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(sim_bridge::math(
        num(args, 0) as u32,
        num(args, 1),
        num(args, 2),
    )))
}

fn sim_control(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(JsValue::from(sim_bridge::control(
        num(args, 0) as i64,
        num(args, 1) as i32,
    )))
}

fn sim_inspect(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let req = args[1].to_string(ctx)?.to_std_string_escaped();
    Ok(JsString::from(sim_bridge::inspect(num(args, 0) as i64, &req).as_str()).into())
}

pub struct BoaHost {
    ctx: Context,
    frame_fn: JsObject,
    gym_fn: JsObject,
    abs_fn: JsObject,
    dispose_fn: JsObject,
}

impl BoaHost {
    pub fn new(parts: &str) -> Result<Self, String> {
        let mut ctx = Context::default();
        type FnPtr = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;
        let builtins: [(&str, FnPtr); 9] = [
            ("__gpb_create", sim_create),
            ("__gpb_advance", sim_advance),
            ("__gpb_tick", sim_tick),
            ("__gpb_pose", sim_pose),
            ("__gpb_frame", sim_frame),
            ("__gpb_random", sim_random),
            ("__gpb_math", sim_math),
            ("__gpb_control", sim_control),
            ("__gpb_inspect", sim_inspect),
        ];
        for (name, f) in builtins {
            ctx.register_global_builtin_callable(
                JsString::from(name),
                3,
                NativeFunction::from_fn_ptr(f),
            )
            .map_err(|e| format!("register {name}: {e}"))?;
        }
        let eval = |ctx: &mut Context, code: &str, label: &str| -> Result<JsValue, String> {
            ctx.eval(Source::from_bytes(code))
                .map_err(|e| format!("boa eval {label}: {e}"))
        };
        eval(
            &mut ctx,
            "globalThis.__aether_game_sim__ = {\
              create: (j) => ({handle: __gpb_create(j)}),\
              advance: __gpb_advance,\
              tick: __gpb_tick,\
              pose: __gpb_pose,\
              frame: __gpb_frame,\
              random: __gpb_random,\
              math: __gpb_math,\
              control: __gpb_control,\
              inspect: (h, r) => JSON.parse(__gpb_inspect(h, JSON.stringify(r))),\
            };",
            "sim_shim",
        )?;
        eval(
            &mut ctx,
            &format!("globalThis.__aether_busy_parts__ = {};", serde_json::to_string(parts).unwrap()),
            "parts",
        )?;
        eval(&mut ctx, BUSY_GAME_JS, "busy_game.js")?;
        eval(&mut ctx, GAME_RUNTIME_JS, "game_runtime.js")?;
        eval(&mut ctx, "__aether_game__.load(__aether_busy_level__)", "load")?;

        let frame_fn = eval(&mut ctx, "__aether_game__.frame", "frame_fn")?
            .as_object()
            .ok_or("frame_fn is not callable")?
            .clone();
        let gym_fn = eval(&mut ctx, "__aether_game__.gym", "gym_fn")?
            .as_object()
            .ok_or("gym_fn is not callable")?
            .clone();
        let abs_fn = eval(&mut ctx, "Math.abs", "abs_fn")?
            .as_object()
            .ok_or("Math.abs is not callable")?
            .clone();
        let dispose_fn = eval(&mut ctx, "__aether_game__.dispose", "dispose_fn")?
            .as_object()
            .ok_or("dispose_fn is not callable")?
            .clone();
        Ok(Self {
            ctx,
            frame_fn,
            gym_fn,
            abs_fn,
            dispose_fn,
        })
    }
}

impl ScriptHost for BoaHost {
    fn frame(&mut self, dt: f64, move_x: f64, move_z: f64, jump: bool) -> Result<Vec<u8>, String> {
        let args = [
            JsValue::from(dt),
            JsValue::from(move_x),
            JsValue::from(move_z),
            JsValue::from(jump),
        ];
        let val = self
            .frame_fn
            .call(&JsValue::undefined(), &args, &mut self.ctx)
            .map_err(|e| format!("boa frame: {e}"))?;
        Ok(read_u8_view(&val, &mut self.ctx))
    }

    fn noop(&mut self) -> Result<f64, String> {
        let val = self
            .abs_fn
            .call(&JsValue::undefined(), &[JsValue::from(1.0)], &mut self.ctx)
            .map_err(|e| format!("boa noop: {e}"))?;
        Ok(val.as_number().unwrap_or(0.0))
    }

    fn gym_step_one(&mut self) -> Result<String, String> {
        let arg = JsValue::from(JsString::from(r#"{"do":"step","ticks":1}"#));
        let val = self
            .gym_fn
            .call(&JsValue::undefined(), &[arg], &mut self.ctx)
            .map_err(|e| format!("boa gym: {e}"))?;
        val.to_string(&mut self.ctx)
            .map(|s| s.to_std_string_escaped())
            .map_err(|e| format!("boa gym to_string: {e}"))
    }

    fn dispose(&mut self) {
        let _ = self.dispose_fn.call(&JsValue::undefined(), &[], &mut self.ctx);
    }
}
