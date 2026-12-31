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

//! The scripts and engine setups the benchmark runs.

use boa_engine::context::HostHooks;
use boa_engine::{js_string, Context, JsValue, Source};

/// The three-live compiler bundle (`three-live-compiler-bundle.min.js`), as
/// the native three-live compiler embeds it.
pub fn three_live_bundle() -> &'static str {
    three_author_engine_asset::EMBEDDED_THREE_AUTHOR_ENGINE_JS
}

/// Representative three-live scenes: primitive-heavy, CSG-heavy and
/// procedural-texture-heavy (the three cases the kernels accelerate).
pub const SCENES: [(&str, &str); 3] = [
    (
        "primitives_100",
        r#"
const mats = [
  new THREE.MeshStandardMaterial({ color: 0x38bdf8, roughness: 0.4 }),
  new THREE.MeshStandardMaterial({ color: 0xf97316, metalness: 0.6 }),
];
for (let i = 0; i < 10; i++) {
  for (let j = 0; j < 10; j++) {
    const geo = (i + j) % 2 === 0
      ? new THREE.BoxGeometry(0.4, 0.4, 0.4)
      : new THREE.SphereGeometry(0.22, 24, 16);
    const m = new THREE.Mesh(geo, mats[(i * 10 + j) % 2]);
    m.name = 'cell_' + i + '_' + j;
    m.position.set(i * 0.5 - 2.25, 0, j * 0.5 - 2.25);
    scene.add(m);
  }
}
"#,
    ),
    (
        "csg_8",
        r#"
const mat = new THREE.MeshStandardMaterial({ color: 0x94a3b8, metalness: 0.8 });
for (let i = 0; i < 8; i++) {
  const block = new THREE.Mesh(new THREE.BoxGeometry(1, 0.6, 1), mat);
  const hole = new THREE.Mesh(new THREE.CylinderGeometry(0.25, 0.25, 1, 32), mat);
  const part = THREE.CSG.subtract(block, hole);
  part.name = 'bracket_' + i;
  part.position.set(i * 1.2 - 4.2, 0, 0);
  scene.add(part);
}
"#,
    ),
    (
        "procedural_textures_4",
        r#"
const presets = ['wood', 'marble', 'brick', 'concrete'];
for (let i = 0; i < presets.length; i++) {
  const mat = new THREE.MeshStandardMaterial({
    color: 0xffffff,
    ...THREE.ProceduralTexture[presets[i]]({ scale: 8, seed: i + 1 }),
  });
  const m = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), mat);
  m.name = presets[i];
  m.position.set(i * 1.3 - 2, 0, 0);
  scene.add(m);
}
"#,
    ),
];

/// What a D3 data join does to 5,000 marks: four `selection.attr` passes, three
/// of them with a callback per node. The engine's JS cost of a chart, without
/// any D3 code.
pub const SELECTION_ATTR_5000: &str = r#"
(function () {
  const nodes = [];
  for (let i = 0; i < 5000; i++) nodes.push({ attrs: {}, d: { x: i, y: (i * 7) % 100 } });
  const sel = {
    attr(name, v) {
      for (let i = 0; i < nodes.length; i++) {
        const n = nodes[i];
        n.attrs[name] = typeof v === 'function' ? v(n.d, i) : v;
      }
      return this;
    },
  };
  const x = (v) => v * 0.5 + 10;
  const y = (v) => 300 - v * 2;
  sel.attr('cx', (d) => x(d.x))
     .attr('cy', (d) => y(d.y))
     .attr('r', 3)
     .attr('fill', (d) => (d.y > 50 ? '#f97316' : '#38bdf8'));
  return nodes.length;
})()
"#;

/// Caps a single `ArrayBuffer` at 16 MiB, as the core's `AetherHostHooks`
/// (`SECURITY_SCRIPT_MAX_BUFFER_BYTES`) and three-live
/// (`SECURITY_3D_MAX_HEAP_BYTES`) both do.
#[derive(Debug, Clone, Copy)]
struct BenchHostHooks;

impl HostHooks for BenchHostHooks {
    fn max_buffer_size(&self, _context: &mut Context) -> u64 {
        16 * 1024 * 1024
    }
}

/// Engine limits a context runs under.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub name: &'static str,
    pub loop_iterations: u64,
    pub recursion: usize,
    pub stack_slots: usize,
}

/// The core's per-event limits for an untrusted script (`core/src/constants.rs`:
/// `SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`, `SECURITY_SCRIPT_MAX_RECURSION_DEPTH`,
/// `SECURITY_SCRIPT_MAX_STACK_SLOTS`).
pub const AETHER_EVENT_LIMITS: Limits =
    Limits { name: "aether_event", loop_iterations: 10_000, recursion: 64, stack_slots: 64 * 1024 };

/// The limits three-live's `engine-requirements.json` asks a host for
/// (`runtimeLimits`).
pub const THREE_LIVE_LIMITS: Limits =
    Limits { name: "three_live", loop_iterations: 250_000, recursion: 256, stack_slots: 262_144 };

/// A fresh context under `limits`.
pub fn new_context(limits: Limits) -> Result<Context, String> {
    let mut context = Context::builder()
        .host_hooks(std::rc::Rc::new(BenchHostHooks))
        .build()
        .map_err(|e| format!("context: {e}"))?;
    let l = context.runtime_limits_mut();
    l.set_loop_iteration_limit(limits.loop_iterations);
    l.set_recursion_limit(limits.recursion);
    l.set_stack_size_limit(limits.stack_slots);
    Ok(context)
}

/// Evaluates `source` and returns the result as a number, or the error.
pub fn eval_number(context: &mut Context, source: &str) -> Result<f64, String> {
    let value = context.eval(Source::from_bytes(source.as_bytes())).map_err(|e| e.to_string())?;
    value.to_number(context).map_err(|e| e.to_string())
}

/// Loads the three-live bundle into `context` (defines `ThreeEngine`).
pub fn load_three_live(context: &mut Context) -> Result<(), String> {
    context
        .eval(Source::from_bytes(three_live_bundle().as_bytes()))
        .map(|_| ())
        .map_err(|e| format!("bundle: {e}"))
}

/// Compiles `scene` with the hosted bundle (`ThreeEngine.compileToGLB`) in
/// `context`, with no native kernels bound: every `__three_live_native_*__`
/// hook falls back to its JS implementation. Returns the GLB size in bytes.
pub fn compile_hosted(context: &mut Context, scene: &str) -> Result<usize, String> {
    context
        .global_object()
        .set(js_string!("__bench_scene__"), JsValue::from(js_string!(scene)), false, context)
        .map_err(|e| e.to_string())?;
    eval_number(context, "ThreeEngine.compileToGLB(__bench_scene__).byteLength").map(|n| n as usize)
}

/// Compiles `scene` with three-live's own native compiler (its Boa, its
/// kernels, its warm thread-local engine). The reference for the hosted path.
pub fn compile_native(scene: &str) -> Result<Vec<u8>, String> {
    three_live_compiler::transcode_three_to_glb(scene)
}

/// Compiles `scene` with the hosted bundle and returns the GLB bytes.
pub fn compile_hosted_bytes(context: &mut Context, scene: &str) -> Result<Vec<u8>, String> {
    context
        .global_object()
        .set(js_string!("__bench_scene__"), JsValue::from(js_string!(scene)), false, context)
        .map_err(|e| e.to_string())?;
    let value = context
        .eval(Source::from_bytes(b"ThreeEngine.compileToGLB(__bench_scene__)"))
        .map_err(|e| e.to_string())?;
    let object = value.as_object().ok_or("compileToGLB did not return an object")?;
    let array = boa_engine::object::builtins::JsUint8Array::from_object(object.clone())
        .map_err(|e| e.to_string())?;
    let len = array.length(context).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let byte = array.get(i, context).map_err(|e| e.to_string())?;
        out.push(byte.to_u32(context).map_err(|e| e.to_string())? as u8);
    }
    Ok(out)
}
