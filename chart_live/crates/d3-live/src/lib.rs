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

//! Standalone Rust `D3Engine` wrapping the clean-room `d3-live` JavaScript bundle on `boa_engine`
//! and `chart_live_accel`, outputting deterministic [`D3Scene`]s, `<svg>` markup, `CL2D`, and
//! `AE2D` binary display lists.

#![forbid(unsafe_code)]

pub mod convert;
mod host;
pub mod lint;
pub mod scene;

use std::fmt;
use std::time::{Duration, Instant};

use boa_engine::context::{ContextBuilder, HostHooks};
use boa_engine::{js_string, Context, JsValue};
pub use chart_live_scene::{ChartScene, Hit, Item};
use serde_json::{json, Value};

pub use crate::convert::{d3_scene_to_chart_scene, d3_scene_to_chart_scene_for_theme};
pub use crate::scene::{
    D3Pick, D3Scene, D3SceneNode, D3Tooltip, D3Tween, Diagnostic, EmittedEvent, InputEvent,
    RunRequest, Severity,
};

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Embedded minified Core IIFE bundle (`globalThis.D3LiveEngine`).
#[cfg(feature = "embedded-bundle")]
pub const ENGINE_BUNDLE_JS: &str = include_str!(env!("D3_LIVE_ENGINE_BUNDLE"));

// A crates.io package carries the bundles in `assets/` (build.rs sets
// `d3_live_packaged`); a checkout reads them from the d3-live npm package.
#[cfg(all(not(feature = "embedded-bundle"), d3_live_packaged))]
pub const ENGINE_BUNDLE_JS: &str = include_str!("../assets/d3-live-engine.min.js");

#[cfg(all(not(feature = "embedded-bundle"), not(d3_live_packaged)))]
pub const ENGINE_BUNDLE_JS: &str =
    include_str!("../../../packages/d3-live/dist/d3-live-engine.min.js");

/// Embedded on-demand specialist chunks evaluated lazily on first symbol access.
#[cfg(feature = "embedded-bundle")]
pub const ENGINE_CHUNKS: &[(&str, &str)] = &[
    ("geo", include_str!(env!("D3_LIVE_CHUNK_GEO"))),
    ("chromatic", include_str!(env!("D3_LIVE_CHUNK_CHROMATIC"))),
    ("delaunay", include_str!(env!("D3_LIVE_CHUNK_DELAUNAY"))),
    ("hierarchy", include_str!(env!("D3_LIVE_CHUNK_HIERARCHY"))),
    ("force", include_str!(env!("D3_LIVE_CHUNK_FORCE"))),
    ("behaviors", include_str!(env!("D3_LIVE_CHUNK_BEHAVIORS"))),
    ("data", include_str!(env!("D3_LIVE_CHUNK_DATA"))),
];

#[cfg(all(not(feature = "embedded-bundle"), d3_live_packaged))]
pub const ENGINE_CHUNKS: &[(&str, &str)] = &[
    ("geo", include_str!("../assets/d3-live-chunk-geo.min.js")),
    ("chromatic", include_str!("../assets/d3-live-chunk-chromatic.min.js")),
    ("delaunay", include_str!("../assets/d3-live-chunk-delaunay.min.js")),
    ("hierarchy", include_str!("../assets/d3-live-chunk-hierarchy.min.js")),
    ("force", include_str!("../assets/d3-live-chunk-force.min.js")),
    ("behaviors", include_str!("../assets/d3-live-chunk-behaviors.min.js")),
    ("data", include_str!("../assets/d3-live-chunk-data.min.js")),
];

#[cfg(all(not(feature = "embedded-bundle"), not(d3_live_packaged)))]
pub const ENGINE_CHUNKS: &[(&str, &str)] = &[
    ("geo", include_str!("../../../packages/d3-live/dist/d3-live-chunk-geo.min.js")),
    ("chromatic", include_str!("../../../packages/d3-live/dist/d3-live-chunk-chromatic.min.js")),
    ("delaunay", include_str!("../../../packages/d3-live/dist/d3-live-chunk-delaunay.min.js")),
    ("hierarchy", include_str!("../../../packages/d3-live/dist/d3-live-chunk-hierarchy.min.js")),
    ("force", include_str!("../../../packages/d3-live/dist/d3-live-chunk-force.min.js")),
    ("behaviors", include_str!("../../../packages/d3-live/dist/d3-live-chunk-behaviors.min.js")),
    ("data", include_str!("../../../packages/d3-live/dist/d3-live-chunk-data.min.js")),
];

/// Resource ceilings enforced by a standalone [`D3Engine`].
#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub execution_ceiling: Duration,
    pub loop_iteration_limit: u64,
    pub recursion_limit: usize,
    pub stack_size_limit: usize,
    pub max_array_buffer_bytes: u64,
    pub max_work_units: u64,
    pub harden_sandbox: bool,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            execution_ceiling: Duration::from_millis(200),
            loop_iteration_limit: 250_000,
            recursion_limit: 256,
            stack_size_limit: 262_144,
            max_array_buffer_bytes: 16 * 1024 * 1024,
            max_work_units: 10_000_000,
            harden_sandbox: true,
        }
    }
}

/// Engine initialization error.
#[derive(Debug, Clone)]
pub struct D3Error(pub String);

impl fmt::Display for D3Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for D3Error {}

#[derive(Debug, Clone, Copy)]
struct BoundedHostHooks(u64);

impl HostHooks for BoundedHostHooks {
    fn max_buffer_size(&self, _context: &mut Context) -> u64 {
        self.0
    }
}

/// Compiled chart output from [`D3Engine::run`].
#[derive(Debug, Clone)]
pub struct D3Output {
    pub d3_scene: D3Scene,
    pub scene: ChartScene,
    pub svg_markup: String,
    pub diagnostics: Vec<Diagnostic>,
    pub emitted: Vec<EmittedEvent>,
    pub is_static_eligible: bool,
}

impl D3Output {
    /// Layout and accessibility findings for this chart (see [`lint`]).
    pub fn lint(&self, data: &Value, theme: &str) -> Vec<Diagnostic> {
        lint::lint_chart(&self.d3_scene, &self.scene, data, theme)
    }

    /// Standalone `<svg xmlns="http://www.w3.org/2000/svg" ...>` markup.
    pub fn svg(&self) -> &str {
        &self.svg_markup
    }

    /// Encodes the flattened [`ChartScene`] to `CL2D` binary bytes.
    pub fn cl2d(&self) -> Vec<u8> {
        self.scene.to_cl2d()
    }

    /// Encodes the flattened [`ChartScene`] to Aether `AE2D` display-list bytes.
    pub fn ae2d(&self) -> Vec<u8> {
        self.scene.to_ae2d()
    }

    /// Serializes metadata, diagnostics, emitted events, and hit regions as JSON.
    pub fn report_json(&self) -> String {
        json!({
            "ok": true,
            "drawn": true,
            "sceneId": self.d3_scene.scene_id,
            "width": self.d3_scene.width,
            "height": self.d3_scene.height,
            "isStaticEligible": self.is_static_eligible,
            "itemCount": self.scene.items.len(),
            "hits": self.d3_scene.picks.iter().map(D3Pick::to_json).collect::<Vec<_>>(),
            "diagnostics": self.diagnostics.iter().map(Diagnostic::to_json).collect::<Vec<_>>(),
            "emitted": self.emitted.iter().map(|e| json!({"name": e.name, "payload": e.payload})).collect::<Vec<_>>(),
        })
        .to_string()
    }
}

/// Incremental result of [`D3Engine::dispatch`] or [`D3Engine::step`].
#[derive(Debug, Clone)]
pub struct D3Patch {
    pub hit: Option<D3Pick>,
    pub mutated: bool,
    pub patches: Option<Vec<Value>>,
    pub d3_scene: D3Scene,
    pub scene: ChartScene,
    pub svg_markup: String,
    pub diagnostics: Vec<Diagnostic>,
    pub emitted: Vec<EmittedEvent>,
}

/// Validation-only report returned by [`D3Engine::validate`].
#[derive(Debug, Clone)]
pub struct ValidationReport {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub mark_count: usize,
    pub pick_count: usize,
    /// Hit target ids, in paint order.
    pub pick_ids: Vec<String>,
    pub is_static_eligible: bool,
}

impl ValidationReport {
    pub fn to_json_string(&self) -> String {
        json!({
            "ok": self.ok,
            "markCount": self.mark_count,
            "pickCount": self.pick_count,
            "pickIds": self.pick_ids,
            "isStaticEligible": self.is_static_eligible,
            "diagnostics": self.diagnostics.iter().map(Diagnostic::to_json).collect::<Vec<_>>(),
        })
        .to_string()
    }
}

/// Warm reusable Boa runtime hosting `D3LiveEngine`.
pub struct D3Engine {
    options: EngineOptions,
    context: Option<Context>,
}

impl D3Engine {
    pub fn new(options: EngineOptions) -> Result<Self, D3Error> {
        let mut engine = Self { options, context: None };
        engine.ensure_context()?;
        Ok(engine)
    }

    fn reset_context(&mut self) {
        self.context = None;
    }

    /// Loads any unloaded specialist chunks needed by `code` before the user script runs, each as
    /// a top-level script of its own. Chunk code never runs inside an author script's frame (Boa
    /// cannot evaluate nested scripts there safely) and never counts against its budgets.
    fn ensure_chunks_for_code(&mut self, code: &str) -> Result<(), Diagnostic> {
        let needed_val =
            self.call_engine_json("requiredChunks", &[Value::String(code.to_string())])?;
        let needed: Vec<String> = needed_val
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        if needed.is_empty() {
            return Ok(());
        }
        let loaded = self.loaded_chunks()?;
        let to_load: Vec<String> = needed.into_iter().filter(|id| !loaded.contains(id)).collect();
        if to_load.is_empty() {
            return Ok(());
        }
        let ctx = self.ensure_context().map_err(|e| Diagnostic::error("DL100", e.to_string()))?;
        let saved_loop_limit = ctx.runtime_limits().loop_iteration_limit();
        ctx.runtime_limits_mut().set_loop_iteration_limit(u64::MAX);
        let mut load_err: Option<Diagnostic> = None;
        for id in &to_load {
            let Some((_, chunk_js)) = ENGINE_CHUNKS.iter().find(|(k, _)| k == id) else {
                load_err =
                    Some(Diagnostic::error("DL100", format!("unknown D3-Live chunk '{id}'")));
                break;
            };
            if let Err((msg, _)) =
                host::eval_source_budgeted(ctx, chunk_js, Instant::now(), Duration::from_secs(2))
            {
                load_err = Some(Diagnostic::error(
                    "DL100",
                    format!("D3LiveEngine chunk '{id}' load failed: {msg}"),
                ));
                break;
            }
        }
        ctx.runtime_limits_mut().set_loop_iteration_limit(saved_loop_limit);
        if let Some(err) = load_err {
            self.reset_context();
            return Err(err);
        }
        let loaded_now = self.loaded_chunks()?;
        if let Some(missing) = to_load.iter().find(|id| !loaded_now.contains(id)) {
            return Err(Diagnostic::error(
                "DL100",
                format!("D3LiveEngine chunk '{missing}' did not register"),
            ));
        }
        Ok(())
    }

    fn ensure_context(&mut self) -> Result<&mut Context, D3Error> {
        if self.context.is_none() {
            let mut ctx = ContextBuilder::default()
                .host_hooks(std::rc::Rc::new(BoundedHostHooks(self.options.max_array_buffer_bytes)))
                .build()
                .map_err(|e| D3Error(format!("Boa context init failed: {e}")))?;
            {
                let lim = ctx.runtime_limits_mut();
                lim.set_loop_iteration_limit(self.options.loop_iteration_limit);
                lim.set_recursion_limit(self.options.recursion_limit);
                lim.set_stack_size_limit(self.options.stack_size_limit);
            }
            host::install_standalone_host(&mut ctx).map_err(D3Error)?;
            host::eval_source_budgeted(
                &mut ctx,
                ENGINE_BUNDLE_JS,
                Instant::now(),
                Duration::from_secs(5),
            )
            .map_err(|(msg, _)| D3Error(format!("D3LiveEngine bundle load failed: {msg}")))?;
            if self.options.harden_sandbox {
                host::eval_source_budgeted(
                    &mut ctx,
                    "D3LiveEngine.installSandboxHardening();",
                    Instant::now(),
                    Duration::from_secs(1),
                )
                .map_err(|(msg, _)| D3Error(format!("Sandbox hardening failed: {msg}")))?;
            }
            self.context = Some(ctx);
        }
        Ok(self.context.as_mut().expect("context initialized"))
    }

    fn call_engine_json(&mut self, method: &str, args_json: &[Value]) -> Result<Value, Diagnostic> {
        let ceiling = self.options.execution_ceiling;
        let max_work = self.options.max_work_units;
        let ctx = self.ensure_context().map_err(|e| Diagnostic::error("DL100", e.to_string()))?;

        let guard = host::BudgetGuard::enter(ceiling, max_work);
        let mut eval_poisoned = false;
        let call_res = (|| -> Result<Value, Diagnostic> {
            let mut js_args = Vec::with_capacity(args_json.len());
            for val in args_json {
                js_args.push(
                    JsValue::from_json(val, ctx)
                        .map_err(|e| Diagnostic::error("DL100", format!("arg JSON: {e}")))?,
                );
            }
            let js_args_arr = boa_engine::object::builtins::JsArray::from_iter(js_args, ctx);
            let global = ctx.global_object();
            global
                .set(js_string!("__d3_call_args__"), js_args_arr, false, ctx)
                .map_err(|e| Diagnostic::error("DL100", e.to_string()))?;
            let expr =
                format!("D3LiveEngine.{method}.apply(D3LiveEngine, globalThis.__d3_call_args__)");
            let eval_out = host::eval_source_budgeted(ctx, &expr, Instant::now(), ceiling);
            let _ = global.set(js_string!("__d3_call_args__"), JsValue::undefined(), false, ctx);
            let out = eval_out.map_err(|(msg, poisoned)| {
                eval_poisoned = poisoned;
                let code = if poisoned
                    || msg.contains("DL204")
                    || msg.contains("loop iteration limit")
                    || msg.contains("recursion limit")
                    || msg.contains("stack size limit")
                {
                    "DL204"
                } else if msg.contains("DL203") {
                    "DL203"
                } else {
                    "DL102"
                };
                Diagnostic::error(code, msg)
            })?;
            out.to_json(ctx)
                .map_err(|e| Diagnostic::error("DL100", format!("result JSON: {e}")))?
                .ok_or_else(|| Diagnostic::error("DL100", "empty engine return"))
        })();

        if eval_poisoned
            || guard.was_poisoned()
            || call_res.as_ref().is_err_and(|d| d.code == "DL204")
        {
            // Drop poisoned Boa context so subsequent calls start fresh.
            self.reset_context();
        }
        call_res
    }

    /// Evaluates a D3 v7 script and builds its retained [`D3Scene`], `<svg>`, and [`ChartScene`].
    pub fn run(&mut self, req: &RunRequest) -> Result<D3Output, Diagnostic> {
        self.ensure_chunks_for_code(&req.code)?;
        let mut req_json = json!({
            "sceneId": req.scene_id,
            "code": req.code,
            "data": req.data,
            "state": req.state,
            "width": req.width,
            "height": req.height,
            "theme": req.theme,
            "maxNodes": req.max_nodes,
            "includeSvg": true,
        });
        if let Some(seed) = req.seed {
            req_json["seed"] = json!(seed);
        }
        let res = self.call_engine_json("compile", &[req_json])?;
        let diagnostics: Vec<Diagnostic> = res
            .get("diagnostics")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(Diagnostic::from_json).collect())
            .unwrap_or_default();

        if res.get("ok").and_then(Value::as_bool) != Some(true) {
            if diagnostics.iter().any(|d| d.code == "DL204") {
                self.reset_context();
            }
            return Err(diagnostics
                .into_iter()
                .find(|d| d.severity == Severity::Error)
                .unwrap_or_else(|| Diagnostic::error("DL102", "D3 compilation failed")));
        }

        let scene_val = res
            .get("scene")
            .ok_or_else(|| Diagnostic::error("DL102", "missing D3Scene payload"))?;
        let d3_scene = D3Scene::from_json(scene_val);
        let chart_scene = d3_scene_to_chart_scene_for_theme(&d3_scene, &req.theme);
        let svg_markup = res
            .get("svg")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| chart_scene.to_svg());
        let emitted = res
            .get("emitted")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(EmittedEvent::from_json).collect())
            .unwrap_or_default();
        let is_static_eligible =
            res.get("isStaticEligible").and_then(Value::as_bool).unwrap_or(false);

        Ok(D3Output {
            d3_scene,
            scene: chart_scene,
            svg_markup,
            diagnostics,
            emitted,
            is_static_eligible,
        })
    }

    /// Dispatches an [`InputEvent`] (pointer, click, zoom, drag, brush) to a mounted scene.
    pub fn dispatch(&mut self, scene_id: &str, event: &InputEvent) -> Result<D3Patch, Diagnostic> {
        let res = self.call_engine_json(
            "dispatch",
            &[Value::String(scene_id.to_string()), event.to_json(), json!({ "includeSvg": true })],
        )?;
        self.decode_patch_response(&res, false)
    }

    /// Dispatches a raw JSON input event (any `InputEventSpec` field, e.g. `cx`/`cy` for zoom).
    pub fn dispatch_json(&mut self, scene_id: &str, event: &Value) -> Result<D3Patch, Diagnostic> {
        let res = self.call_engine_json(
            "dispatch",
            &[Value::String(scene_id.to_string()), event.clone(), json!({ "includeSvg": true })],
        )?;
        self.decode_patch_response(&res, false)
    }

    /// Advances active transitions and virtual timers on `scene_id` by `dt_ms` milliseconds.
    pub fn step(&mut self, scene_id: &str, dt_ms: f64) -> Result<D3Patch, Diagnostic> {
        let res = self.call_engine_json(
            "step",
            &[Value::String(scene_id.to_string()), json!(dt_ms), json!({ "includeSvg": true })],
        )?;
        self.decode_patch_response(&res, false)
    }

    /// Releases a mounted scene session from the engine.
    pub fn drop_scene(&mut self, scene_id: &str) -> bool {
        self.call_engine_json("drop", &[Value::String(scene_id.to_string())])
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// Returns the IDs of on-demand specialist chunks currently loaded in this warm Boa realm.
    pub fn loaded_chunks(&mut self) -> Result<Vec<String>, Diagnostic> {
        let val = self.call_engine_json("loadedChunkIds", &[])?;
        Ok(val
            .as_array()
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default())
    }

    /// Validates a D3 script: compiles it, then lints the drawn chart (`DL4xx` layout, `DL6xx`
    /// accessibility; see [`lint`]). `ok` is false when compilation or lint found an error.
    pub fn validate(&mut self, req: &RunRequest) -> ValidationReport {
        let mut probe = req.clone();
        probe.scene_id = format!("__validate_{}", req.scene_id);
        let result = self.run(&probe);
        self.drop_scene(&probe.scene_id);
        match result {
            Ok(out) => {
                let mut diagnostics = out.diagnostics.clone();
                let lint = out.lint(&req.data, &req.theme);
                diagnostics.extend(
                    lint.into_iter().filter(|l| !out.diagnostics.iter().any(|d| d.code == l.code)),
                );
                ValidationReport {
                    ok: !diagnostics.iter().any(|d| d.severity == Severity::Error),
                    diagnostics,
                    mark_count: count_marks(&out.d3_scene.tree),
                    pick_count: out.d3_scene.picks.len(),
                    pick_ids: out.d3_scene.picks.iter().map(|p| p.id.clone()).collect(),
                    is_static_eligible: out.is_static_eligible,
                }
            }
            Err(diag) => ValidationReport {
                ok: false,
                diagnostics: vec![diag],
                mark_count: 0,
                pick_count: 0,
                pick_ids: Vec::new(),
                is_static_eligible: false,
            },
        }
    }

    fn decode_patch_response(&self, res: &Value, dark_theme: bool) -> Result<D3Patch, Diagnostic> {
        let hit = res.get("hit").filter(|v| !v.is_null()).map(D3Pick::from_json);
        let mutated = res.get("mutated").and_then(Value::as_bool).unwrap_or(false);
        let patches = res.get("patches").and_then(Value::as_array).cloned();
        let scene_val = res
            .get("scene")
            .ok_or_else(|| Diagnostic::error("DL102", "missing scene in dispatch response"))?;
        let d3_scene = D3Scene::from_json(scene_val);
        let chart_scene = d3_scene_to_chart_scene(&d3_scene, dark_theme);
        let svg_markup = res
            .get("svg")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| chart_scene.to_svg());
        let diagnostics = res
            .get("diagnostics")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(Diagnostic::from_json).collect())
            .unwrap_or_default();
        let emitted = res
            .get("emitted")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(EmittedEvent::from_json).collect())
            .unwrap_or_default();

        Ok(D3Patch {
            hit,
            mutated,
            patches,
            d3_scene,
            scene: chart_scene,
            svg_markup,
            diagnostics,
            emitted,
        })
    }
}

/// Drawn elements (everything but `svg`, `g`, `defs` and `clipPath` containers).
fn count_marks(node: &D3SceneNode) -> usize {
    let own = usize::from(!matches!(node.tag.as_str(), "svg" | "g" | "defs" | "clipPath"));
    own + node.children.iter().map(count_marks).sum::<usize>()
}

/// One-shot convenience render helper using default [`EngineOptions`].
pub fn render(req: &RunRequest) -> Result<D3Output, Diagnostic> {
    let mut engine =
        D3Engine::new(EngineOptions::default()).map_err(|e| Diagnostic::error("DL100", e.0))?;
    engine.run(req)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closures_capturing_function_locals_run() {
        // Boa's `Function` constructor mis-resolves `let`/`const` captured by nested closures
        // (a VM panic); the engine compiles author scripts through global eval instead.
        let req = RunRequest::new(
            r##"
            function above(rows, min) { const floor = min; return rows.filter(d => d >= floor); }
            const make = (k) => { let n = k; return () => n; };
            emit("rows", above([1, 2, 3], 2));
            emit("k", make(7)());
            "##,
        );
        let out = render(&req).expect("closures compile");
        let names: Vec<&str> = out.emitted.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["rows", "k"]);
        assert_eq!(out.emitted[0].payload, serde_json::json!([2, 3]));
        assert_eq!(out.emitted[1].payload, serde_json::json!(7));
    }

    #[test]
    fn constant_tick_formats_and_math_random_are_supported_and_seeded() {
        // `.tickFormat('')` is the usual gridline idiom; `Math.random` ids must not break
        // cross-engine determinism.
        let code = r##"
            const x = d3.scaleLinear().domain([0, 10]).range([20, 300]);
            svg.append("g").attr("id", "grid").call(d3.axisBottom(x).ticks(5).tickSize(-100).tickFormat(""));
            svg.append("clipPath").attr("id", "clip-" + Math.random().toString(36).slice(2));
            "##;
        let a = render(&RunRequest::new(code)).expect("constant tick format renders");
        let b = render(&RunRequest::new(code)).expect("renders again");
        assert_eq!(a.svg(), b.svg());
        assert!(!a.svg().contains(">0<"), "tick labels are empty");
    }

    #[test]
    fn mouseover_fires_when_the_pointer_enters_a_mark() {
        let mut engine = D3Engine::new(EngineOptions::default()).expect("engine");
        let req = RunRequest::new(
            r##"
            svg.append("rect").attr("id", "a").attr("x", 0).attr("y", 0).attr("width", 50).attr("height", 50)
              .on("mouseover", () => emit("over", "a")).on("mouseout", () => emit("out", "a"));
            "##,
        );
        engine.run(&req).expect("runs");
        let names = |p: &D3Patch| p.emitted.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let moved = engine
            .dispatch_json(
                &req.scene_id,
                &serde_json::json!({"type": "pointermove", "x": 10, "y": 10}),
            )
            .expect("move");
        assert_eq!(names(&moved), ["over"]);
        let again = engine
            .dispatch_json(
                &req.scene_id,
                &serde_json::json!({"type": "pointermove", "x": 12, "y": 12}),
            )
            .expect("move");
        assert!(names(&again).is_empty(), "no second mouseover while inside");
        let left = engine
            .dispatch_json(
                &req.scene_id,
                &serde_json::json!({"type": "pointerleave", "x": 200, "y": 200}),
            )
            .expect("leave");
        assert_eq!(names(&left), ["out"]);
    }

    #[test]
    fn renders_static_bar_chart_and_encodes_cl2d_and_ae2d() {
        let req = RunRequest::new(
            r##"
            const x = d3.scaleBand().domain(["A", "B", "C"]).range([30, width - 10]).padding(0.2);
            const y = d3.scaleLinear().domain([0, 100]).range([height - 20, 10]);
            svg.selectAll("rect").data([25, 75, 50]).join("rect")
              .attr("id", (_, i) => "bar-" + i)
              .attr("x", (_, i) => x(["A", "B", "C"][i]))
              .attr("y", d => y(d))
              .attr("width", x.bandwidth())
              .attr("height", d => y(0) - y(d))
              .attr("fill", "#2563eb");
            "##,
        );
        let out = render(&req).expect("bar chart compiles");
        assert!(out.is_static_eligible);
        assert!(out.svg().starts_with("<svg"));
        assert_eq!(out.d3_scene.picks.len(), 3);

        let cl2d = out.cl2d();
        let decoded = ChartScene::from_cl2d(&cl2d).expect("valid CL2D");
        assert_eq!(decoded.hits.len(), 3);
        assert!(decoded.hit("bar-1").is_some());

        let ae2d = out.ae2d();
        assert!(ae2d.starts_with(b"AE2D"));
    }

    #[test]
    fn preempts_infinite_loops_and_recovers_next_run() {
        let mut engine = D3Engine::new(EngineOptions {
            loop_iteration_limit: 5_000,
            execution_ceiling: Duration::from_millis(100),
            ..EngineOptions::default()
        })
        .unwrap();
        let err = engine.run(&RunRequest::new("while (true) {}")).unwrap_err();
        assert_eq!(err.code, "DL204");

        // Subsequent valid chart succeeds on freshly recovered Boa context.
        let ok = engine
            .run(&RunRequest::new(
                r#"svg.append("circle").attr("cx", 50).attr("cy", 50).attr("r", 10);"#,
            ))
            .expect("recovered context");
        assert_eq!(ok.scene.items.len(), 1);
    }

    #[test]
    fn link_picks_carry_edge_endpoints_into_cl2d() {
        let req = RunRequest::new(
            r##"
            const nodes = [{id: "API", x: 20, y: 20}, {id: "DB", x: 200, y: 120}, {id: "Cache", x: 200, y: 20}];
            const byId = new Map(nodes.map(n => [n.id, n]));
            const links = [{source: byId.get("API"), target: byId.get("DB")}, {source: "API", target: "Cache"}];
            svg.selectAll("line").data(links).join("line")
              .attr("x1", d => (typeof d.source === "string" ? byId.get(d.source) : d.source).x)
              .attr("y1", d => (typeof d.source === "string" ? byId.get(d.source) : d.source).y)
              .attr("x2", d => (typeof d.target === "string" ? byId.get(d.target) : d.target).x)
              .attr("y2", d => (typeof d.target === "string" ? byId.get(d.target) : d.target).y)
              .attr("stroke", "#888").attr("stroke-width", 2)
              .on("click", () => {});
            svg.append("path").attr("d", "M20,200 L220,200 L220,220 Z").attr("fill", "#ccc")
              .attr("data-from", "Q1").attr("data-to", "Q2").attr("data-pick-kind", "edge")
              .on("click", () => {});
            svg.selectAll("circle").data(nodes).join("circle")
              .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 8).on("click", () => {});
            "##,
        );
        let out = render(&req).expect("graph compiles");
        let edges: Vec<_> = out.d3_scene.picks.iter().filter(|p| p.kind == "edge").collect();
        assert_eq!(edges.len(), 3, "{:?}", out.d3_scene.picks);
        assert_eq!(edges[0].from.as_deref(), Some("API"));
        assert_eq!(edges[0].to.as_deref(), Some("DB"));
        assert_eq!(edges[0].id, "API->DB");
        assert_eq!(edges[1].to.as_deref(), Some("Cache"));
        assert_eq!(edges[2].from.as_deref(), Some("Q1"));
        let marks = out.d3_scene.picks.iter().filter(|p| p.kind == "mark").count();
        assert_eq!(marks, 3);

        let decoded = ChartScene::from_cl2d(&out.cl2d()).expect("valid CL2D");
        let hit = decoded.hit("API->DB").expect("edge hit survives CL2D");
        assert_eq!((hit.from.as_deref(), hit.to.as_deref()), (Some("API"), Some("DB")));
    }

    #[test]
    fn css_color_drives_current_color_and_auto_keeps_tokens() {
        let req = RunRequest::new(
            r##"const g = svg.append("g").attr("color", "#ff0000");
                g.append("line").attr("x1", 0).attr("y1", 10).attr("x2", 100).attr("y2", 10).attr("stroke", "currentColor");
                svg.append("text").attr("x", 10).attr("y", 50).text("Ink");"##,
        )
        .with_theme("auto");
        let out = render(&req).unwrap();
        let line = out.scene.items.iter().find(|i| matches!(i, Item::Line { .. })).unwrap();
        let Item::Line { stroke, .. } = line else { unreachable!() };
        assert_eq!(stroke.color, "#ff0000");
        let text = out.scene.items.iter().find(|i| matches!(i, Item::Text { .. })).unwrap();
        let Item::Text { fill, .. } = text else { unreachable!() };
        assert_eq!(fill, "var(--chart-text, #0f172a)");
    }
}
