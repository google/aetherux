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

//! BENCHMARK-ONLY QuickJS (`rquickjs` 0.9) host running `busy_game.js` + `game_runtime.js` on the
//! dedicated benchmark thread. Never shipped in any production package.

use crate::sim_bridge::{self, BUSY_GAME_JS, GAME_RUNTIME_JS};
use crate::ScriptHost;
use rquickjs::{CatchResultExt, Context, Ctx, Function, Object, Runtime, TypedArray, Value};

fn format_qjs_err<'js>(ctx: &Ctx<'js>, err: rquickjs::CaughtError<'js>) -> String {
    match err {
        rquickjs::CaughtError::Exception(ex) => ex
            .message()
            .unwrap_or_else(|| format!("{ex:?}")),
        other => {
            let _ = ctx;
            format!("{other:?}")
        }
    }
}

fn qjs_tick<'js>(c: Ctx<'js>, h: f64, req: TypedArray<'js, f64>) -> rquickjs::Result<Value<'js>> {
    let compact = sim_bridge::tick_compact(h as i64, req.as_ref());
    Ok(TypedArray::<f64>::new(c, compact)?.into_value())
}

fn qjs_pose<'js>(c: Ctx<'js>, h: f64) -> rquickjs::Result<Value<'js>> {
    Ok(TypedArray::<f32>::new(c, sim_bridge::poses(h as i64))?.into_value())
}

fn qjs_frame<'js>(
    c: Ctx<'js>,
    h: f64,
    cam: TypedArray<'js, f64>,
    text: String,
) -> rquickjs::Result<Value<'js>> {
    let packed = sim_bridge::pack_frame(h as i64, cam.as_ref(), text.as_bytes());
    Ok(TypedArray::<u8>::new(c, packed)?.into_value())
}

fn qjs_random<'js>(c: Ctx<'js>, h: f64, count: usize) -> rquickjs::Result<Value<'js>> {
    Ok(TypedArray::<f64>::new(c, sim_bridge::random_batch(h as i64, count))?.into_value())
}

pub struct QuickJsHost {
    _rt: Runtime,
    ctx: Context,
}

impl QuickJsHost {
    pub fn new(parts: &str) -> Result<Self, String> {
        let rt = Runtime::new().map_err(|e| format!("qjs runtime: {e}"))?;
        let ctx = Context::full(&rt).map_err(|e| format!("qjs context: {e}"))?;
        ctx.with(|ctx| -> Result<(), String> {
            let globals = ctx.globals();
            let sim = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
            sim.set(
                "create_",
                Function::new(ctx.clone(), |json: String| sim_bridge::create(&json) as f64)
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "advance",
                Function::new(ctx.clone(), |h: f64, dt: f64, most: u32| {
                    sim_bridge::advance(h as i64, dt, most)
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "tick",
                Function::new(ctx.clone(), qjs_tick).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "pose",
                Function::new(ctx.clone(), qjs_pose).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "frame",
                Function::new(ctx.clone(), qjs_frame).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "control",
                Function::new(ctx.clone(), |h: f64, action: i32| {
                    sim_bridge::control(h as i64, action)
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "random",
                Function::new(ctx.clone(), qjs_random).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "math",
                Function::new(ctx.clone(), |f: u32, a: f64, b: f64| {
                    sim_bridge::math(f, a, b)
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            sim.set(
                "inspect_",
                Function::new(ctx.clone(), |h: f64, req: String| {
                    sim_bridge::inspect(h as i64, &req)
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

            globals
                .set("__aether_game_sim__", sim)
                .map_err(|e| e.to_string())?;
            ctx.eval::<(), _>(
                "__aether_game_sim__.create = (j) => ({handle: __aether_game_sim__.create_(j)});\
                 __aether_game_sim__.inspect = (h, r) => JSON.parse(__aether_game_sim__.inspect_(h, JSON.stringify(r)));",
            )
            .catch(&ctx)
            .map_err(|e| format!("qjs shim: {}", format_qjs_err(&ctx, e)))?;
            globals
                .set("__aether_busy_parts__", parts)
                .map_err(|e| e.to_string())?;
            ctx.eval::<(), _>(BUSY_GAME_JS)
                .catch(&ctx)
                .map_err(|e| format!("qjs busy_game.js: {}", format_qjs_err(&ctx, e)))?;
            ctx.eval::<(), _>(GAME_RUNTIME_JS)
                .catch(&ctx)
                .map_err(|e| format!("qjs game_runtime.js: {}", format_qjs_err(&ctx, e)))?;
            ctx.eval::<(), _>("__aether_game__.load(__aether_busy_level__)")
                .catch(&ctx)
                .map_err(|e| format!("qjs load: {}", format_qjs_err(&ctx, e)))?;
            Ok(())
        })?;
        Ok(Self { _rt: rt, ctx })
    }
}

impl ScriptHost for QuickJsHost {
    fn frame(&mut self, dt: f64, move_x: f64, move_z: f64, jump: bool) -> Result<Vec<u8>, String> {
        self.ctx.with(|ctx| {
            let game: Object = ctx
                .globals()
                .get("__aether_game__")
                .map_err(|e| e.to_string())?;
            let f: Function = game.get("frame").map_err(|e| e.to_string())?;
            let arr: TypedArray<u8> = f
                .call((dt, move_x, move_z, jump))
                .catch(&ctx)
                .map_err(|e| format!("qjs frame: {}", format_qjs_err(&ctx, e)))?;
            let bytes: &[u8] = arr.as_ref();
            Ok(bytes.to_vec())
        })
    }

    fn noop(&mut self) -> Result<f64, String> {
        self.ctx.with(|ctx| {
            let math: Object = ctx.globals().get("Math").map_err(|e| e.to_string())?;
            let abs: Function = math.get("abs").map_err(|e| e.to_string())?;
            abs.call((1.0f64,))
                .catch(&ctx)
                .map_err(|e| format!("qjs noop: {}", format_qjs_err(&ctx, e)))
        })
    }

    fn gym_step_one(&mut self) -> Result<String, String> {
        self.ctx.with(|ctx| {
            let game: Object = ctx
                .globals()
                .get("__aether_game__")
                .map_err(|e| e.to_string())?;
            let gym: Function = game.get("gym").map_err(|e| e.to_string())?;
            gym.call((r#"{"do":"step","ticks":1}"#,))
                .catch(&ctx)
                .map_err(|e| format!("qjs gym: {}", format_qjs_err(&ctx, e)))
        })
    }

    fn dispose(&mut self) {
        self.ctx.with(|ctx| {
            let _ = ctx.eval::<(), _>("__aether_game__.dispose()");
        });
    }
}
