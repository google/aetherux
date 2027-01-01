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

//! Plays `busy_game.js` in Aether's script engine, the way `<GameView>` does on a phone, and
//! reports how long a frame takes for the thread that asks for it.
//!
//! `frame_bench [seconds] [--paced]`: `--paced` waits for the next 60 Hz frame as a phone would,
//! which lets caches go cold; otherwise frames run back to back.

use aether_client_core_shared::script_modules::{
    call_module, register_kernel_library, register_module, ModuleArg, ModuleLimits, ModuleSpec,
    ModuleValue,
};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

fn load_simulation(library: &str) {
    let [table, abi, free] =
        ["table", "abi_version", "free"].map(|name| format!("three_live_sim_kernel_{name}"));
    // SAFETY: a library built from three-live's simulation/core, with the exports it documents.
    unsafe { register_kernel_library("three-live-simulation", library, &table, &abi, &free) }
        .unwrap();
}

fn call(function: &str, args: Vec<ModuleArg>) -> ModuleValue {
    call_module("game", &format!("__aether_game__.{function}"), args).unwrap()
}

fn main() {
    let library = std::env::var("AETHER_SIM_LIB").expect("set AETHER_SIM_LIB");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paced = args.iter().any(|a| a == "--paced");
    let seconds: u64 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(60);
    load_simulation(&library);
    register_module(ModuleSpec {
        name: "game".into(),
        sources: vec![
            format!("globalThis.__aether_busy_parts__ = {:?}", std::env::var("PARTS").unwrap_or("drones,balls,events,cos,hud".into())),
            include_str!("busy_game.js").into(),
            include_str!("../js/game_runtime.js").into(),
            "__aether_game__.load(__aether_busy_level__)".into(),
        ],
        chunks: Default::default(),
        limits: ModuleLimits { call_ceiling_ms: 2000, loop_iterations: 1_000_000, ..Default::default() },
        kernel_extensions: vec!["three-live-simulation".into()],
    })
    .unwrap();
    let frames = seconds * 60;
    let mut times = Vec::with_capacity(frames as usize);
    let begin = Instant::now();
    let mut bytes = 0;
    for i in 0..frames {
        if paced {
            std::thread::sleep((begin + FRAME * i as u32).saturating_duration_since(Instant::now()));
        }
        let angle = i as f64 * 0.02;
        let input = vec![
            ModuleArg::Number(1.0 / 60.0),
            ModuleArg::Number(angle.cos()),
            ModuleArg::Number(angle.sin()),
            ModuleArg::Bool(i % 90 == 0),
        ];
        let start = Instant::now();
        let ModuleValue::Bytes(out) = call("frame", input) else { panic!("no frame") };
        times.push(start.elapsed().as_secs_f64() * 1e3);
        bytes += out.len();
    }
    let report = |name: &str, times: &[f64]| {
        let mut sorted = times.to_vec();
        sorted.sort_by(f64::total_cmp);
        let at = |share: f64| sorted[((sorted.len() - 1) as f64 * share) as usize];
        println!("{name:12} p50 {:.3} ms  p99 {:.3} ms  p99.9 {:.3} ms  max {:.3} ms", at(0.5), at(0.99), at(0.999), at(1.0));
    };
    report("whole run", &times[60..]);
    let minute = times.len().min(3600);
    report("first minute", &times[60..minute]);
    report("last minute", &times[times.len() - minute + 60..]);
    println!("{} frames, {} bytes per frame", frames, bytes as u64 / frames);
    let mut crossing: Vec<f64> = (0..1000)
        .map(|_| {
            let start = Instant::now();
            call_module("game", "Math.abs", vec![ModuleArg::Number(1.0)]).unwrap();
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    crossing.sort_by(f64::total_cmp);
    println!("calling the engine for nothing: p50 {:.3} ms  p99 {:.3} ms", crossing[500], crossing[990]);
    if let ModuleValue::String(end) = call("gym", vec![ModuleArg::String(r#"{"do":"step","ticks":1}"#.into())]) {
        let end: serde_json::Value = serde_json::from_str(&end).unwrap();
        println!("tick {} state hash {} score {}", end["tick"], end["hash"], end["state"]["score"]);
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")) {
            println!("{line}");
        }
    }
}
