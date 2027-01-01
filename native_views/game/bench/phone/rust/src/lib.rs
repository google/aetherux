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

//! BENCHMARK-ONLY M0 game-script frame benchmark for Pixel 8a and iPhone 15.
//!
//! Runs `busy_game.js` (100 scripted drones + 20 trigger pads + 20 balls + HUD updates) and
//! `game_runtime.js` over `three-live-sim-core` on a dedicated 8 MiB worker thread, measuring:
//! - End-to-end frame latency including the caller -> worker -> caller thread crossing.
//! - Pure worker thread crossing + empty JS call (`Math.abs(1.0)`).
//! - Whole run, first minute, and last minute percentiles (p50, p95, p99, p99.9, max, mean).
//! - Final simulation tick, state hash, and score (for cross-engine determinism verification).

#[cfg(feature = "boa")]
mod boa_host;
#[cfg(feature = "quickjs")]
mod qjs_host;
pub mod sim_bridge;

use serde::Serialize;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_PARTS: &str = "drones,balls,events,cos,hud";

pub trait ScriptHost {
    fn frame(&mut self, dt: f64, move_x: f64, move_z: f64, jump: bool) -> Result<Vec<u8>, String>;
    fn noop(&mut self) -> Result<f64, String>;
    fn gym_step_one(&mut self) -> Result<String, String>;
    fn dispose(&mut self);
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub samples: usize,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub p99_9_ms: f64,
    pub max_ms: f64,
    pub over_4ms: usize,
    pub over_16_67ms: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub engine: String,
    pub seconds: u64,
    pub frames: usize,
    pub paced: bool,
    pub parts: String,
    pub bytes_per_frame: usize,
    pub whole: Stats,
    pub first_minute: Stats,
    pub last_minute: Stats,
    pub crossing_noop: Stats,
    pub tick: u64,
    pub hash: String,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rss_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hwm_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn summarize(samples: &[f64]) -> Stats {
    if samples.is_empty() {
        return Stats {
            samples: 0,
            mean_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            p99_9_ms: 0.0,
            max_ms: 0.0,
            over_4ms: 0,
            over_16_67ms: 0,
        };
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    let sum: f64 = sorted.iter().sum();
    Stats {
        samples: sorted.len(),
        mean_ms: round3(sum / sorted.len() as f64),
        p50_ms: round3(at(0.50)),
        p95_ms: round3(at(0.95)),
        p99_ms: round3(at(0.99)),
        p99_9_ms: round3(at(0.999)),
        max_ms: round3(*sorted.last().unwrap()),
        over_4ms: sorted.iter().filter(|&&v| v > 4.0).count(),
        over_16_67ms: sorted.iter().filter(|&&v| v > 16.6667).count(),
    }
}

fn read_proc_memory() -> (Option<u64>, Option<u64>) {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return (None, None);
    };
    let mut rss = None;
    let mut hwm = None;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss = rest.split_whitespace().next().and_then(|s| s.parse().ok());
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            hwm = rest.split_whitespace().next().and_then(|s| s.parse().ok());
        }
    }
    (rss, hwm)
}

enum Req {
    Frame {
        dt: f64,
        move_x: f64,
        move_z: f64,
        jump: bool,
    },
    Noop,
    GymStepOne,
    Shutdown,
}

enum Resp {
    Frame(Result<Vec<u8>, String>),
    Noop(Result<f64, String>),
    Gym(Result<String, String>),
}

fn make_host(engine: &str, parts: &str) -> Result<Box<dyn ScriptHost>, String> {
    match engine {
        #[cfg(feature = "boa")]
        "boa" => Ok(Box::new(boa_host::BoaHost::new(parts)?)),
        #[cfg(feature = "quickjs")]
        "quickjs" | "qjs" => Ok(Box::new(qjs_host::QuickJsHost::new(parts)?)),
        other => Err(format!("unknown or disabled engine '{other}' (expected boa or quickjs)")),
    }
}

/// Matches AetherUX's `core/src/boa_worker.rs`: disables Android 11+ Scudo ARM64 heap pointer
/// tagging (TBI/MTE `0xb400...`) so Boa 0.21 can keep its faster 8-byte NaN-boxed `JsValue`.
fn disable_android_heap_pointer_tagging_for_nan_boxing() {
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    {
        use std::sync::Once;
        static DISABLE_TAGGING: Once = Once::new();
        DISABLE_TAGGING.call_once(|| {
            const M_BIONIC_SET_HEAP_TAGGING_LEVEL: std::ffi::c_int = -204;
            extern "C" {
                fn dlsym(
                    handle: *mut std::ffi::c_void,
                    symbol: *const std::ffi::c_char,
                ) -> *mut std::ffi::c_void;
            }
            type MalloptFn =
                unsafe extern "C" fn(std::ffi::c_int, std::ffi::c_int) -> std::ffi::c_int;
            unsafe {
                let sym = dlsym(std::ptr::null_mut(), b"mallopt\0".as_ptr().cast());
                if !sym.is_null() {
                    let mallopt: MalloptFn = std::mem::transmute(sym);
                    let _ = mallopt(M_BIONIC_SET_HEAP_TAGGING_LEVEL, 0);
                }
            }
        });
    }
}

pub fn run(engine: &str, seconds: u64, paced: bool, parts: &str) -> Result<Report, String> {
    let engine_name = match engine {
        "qjs" => "quickjs",
        other => other,
    };
    if engine_name == "boa" {
        disable_android_heap_pointer_tagging_for_nan_boxing();
    }
    let (req_tx, req_rx) = mpsc::sync_channel::<Req>(1);
    let (resp_tx, resp_rx) = mpsc::sync_channel::<Resp>(1);
    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);

    let eng_owned = engine_name.to_string();
    let parts_owned = parts.to_string();
    let handle = std::thread::Builder::new()
        .name(format!("gpb-{eng_owned}"))
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || {
            let mut host = match make_host(&eng_owned, &parts_owned) {
                Ok(h) => {
                    let _ = init_tx.send(Ok(()));
                    h
                }
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                    return;
                }
            };
            while let Ok(req) = req_rx.recv() {
                match req {
                    Req::Frame {
                        dt,
                        move_x,
                        move_z,
                        jump,
                    } => {
                        let _ = resp_tx.send(Resp::Frame(host.frame(dt, move_x, move_z, jump)));
                    }
                    Req::Noop => {
                        let _ = resp_tx.send(Resp::Noop(host.noop()));
                    }
                    Req::GymStepOne => {
                        let _ = resp_tx.send(Resp::Gym(host.gym_step_one()));
                    }
                    Req::Shutdown => break,
                }
            }
            host.dispose();
        })
        .map_err(|e| format!("spawn worker: {e}"))?;

    init_rx
        .recv()
        .map_err(|_| "worker exited during init".to_string())??;

    let total_seconds = seconds.max(2);
    let frames = (total_seconds * 60) as usize;
    let mut times = Vec::with_capacity(frames);
    let mut total_bytes: usize = 0;
    let begin = Instant::now();

    for i in 0..frames {
        if paced {
            let target = begin + FRAME * (i as u32);
            if let Some(wait) = target.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
        }
        let angle = i as f64 * 0.02;
        let start = Instant::now();
        req_tx
            .send(Req::Frame {
                dt: 1.0 / 60.0,
                move_x: angle.cos(),
                move_z: angle.sin(),
                jump: i % 90 == 0,
            })
            .map_err(|_| "worker disconnected".to_string())?;
        let out = match resp_rx.recv().map_err(|_| "worker disconnected".to_string())? {
            Resp::Frame(r) => r?,
            _ => return Err("unexpected worker response".to_string()),
        };
        times.push(start.elapsed().as_secs_f64() * 1e3);
        total_bytes += out.len();
    }

    let mut crossing = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        req_tx
            .send(Req::Noop)
            .map_err(|_| "worker disconnected".to_string())?;
        match resp_rx.recv().map_err(|_| "worker disconnected".to_string())? {
            Resp::Noop(r) => {
                r?;
            }
            _ => return Err("unexpected worker response".to_string()),
        }
        crossing.push(start.elapsed().as_secs_f64() * 1e3);
    }

    req_tx
        .send(Req::GymStepOne)
        .map_err(|_| "worker disconnected".to_string())?;
    let gym_json = match resp_rx.recv().map_err(|_| "worker disconnected".to_string())? {
        Resp::Gym(r) => r?,
        _ => return Err("unexpected worker response".to_string()),
    };

    let _ = req_tx.send(Req::Shutdown);
    let _ = handle.join();

    let gym_val: serde_json::Value =
        serde_json::from_str(&gym_json).map_err(|e| format!("parse gym json: {e}"))?;
    let tick = gym_val["tick"].as_u64().unwrap_or(0);
    let hash = gym_val["hash"].as_str().unwrap_or("").to_string();
    let score = gym_val["state"]["score"].as_f64().unwrap_or(0.0);

    // Skip the first 60 warmup frames (1 second) when summarizing.
    let warmup = 60.min(times.len().saturating_sub(1));
    let minute = times.len().min(3600);
    let last_start = times.len().saturating_sub(minute).max(warmup);
    let (rss_kb, hwm_kb) = read_proc_memory();

    Ok(Report {
        engine: engine_name.to_string(),
        seconds: total_seconds,
        frames,
        paced,
        parts: parts.to_string(),
        bytes_per_frame: total_bytes / frames.max(1),
        whole: summarize(&times[warmup..]),
        first_minute: summarize(&times[warmup..minute.max(warmup)]),
        last_minute: summarize(&times[last_start..]),
        crossing_noop: summarize(&crossing),
        tick,
        hash,
        score,
        rss_kb,
        hwm_kb,
        error: None,
    })
}

pub fn run_json(engine: &str, seconds: u64, paced: bool, parts: &str) -> String {
    match run(engine, seconds, paced, parts) {
        Ok(report) => serde_json::to_string_pretty(&report).unwrap_or_else(|e| format!(r#"{{"error":"{e}"}}"#)),
        Err(err) => serde_json::json!({ "engine": engine, "error": err }).to_string(),
    }
}

pub fn format_summary(r: &Report) -> String {
    let mut s = format!(
        "[{}] {}s ({} frames, {}) | whole p50={:.3} p95={:.3} p99={:.3} p99.9={:.3} max={:.3} ms (>{}ms: {})\n",
        r.engine,
        r.seconds,
        r.frames,
        if r.paced { "paced 60Hz" } else { "unpaced" },
        r.whole.p50_ms,
        r.whole.p95_ms,
        r.whole.p99_ms,
        r.whole.p99_9_ms,
        r.whole.max_ms,
        4,
        r.whole.over_4ms,
    );
    s.push_str(&format!(
        "  1st min p50={:.3} p99={:.3} max={:.3} | last min p50={:.3} p99={:.3} max={:.3} ms\n",
        r.first_minute.p50_ms,
        r.first_minute.p99_ms,
        r.first_minute.max_ms,
        r.last_minute.p50_ms,
        r.last_minute.p99_ms,
        r.last_minute.max_ms,
    ));
    s.push_str(&format!(
        "  thread crossing (noop): p50={:.3} p99={:.3} max={:.3} ms | {} B/frame\n",
        r.crossing_noop.p50_ms, r.crossing_noop.p99_ms, r.crossing_noop.max_ms, r.bytes_per_frame
    ));
    s.push_str(&format!(
        "  tick={} score={} hash={}",
        r.tick, r.score, r.hash
    ));
    if let (Some(rss), Some(hwm)) = (r.rss_kb, r.hwm_kb) {
        s.push_str(&format!(" | RSS={} KB HWM={} KB", rss, hwm));
    }
    s
}

// ---- C ABI for iOS / macOS ----

#[no_mangle]
pub unsafe extern "C" fn gpb_run_json(
    engine: *const c_char,
    seconds: u64,
    paced: bool,
    parts: *const c_char,
) -> *mut c_char {
    let eng = if engine.is_null() {
        "boa"
    } else {
        CStr::from_ptr(engine).to_str().unwrap_or("boa")
    };
    let pts = if parts.is_null() {
        DEFAULT_PARTS
    } else {
        let s = CStr::from_ptr(parts).to_str().unwrap_or("");
        if s.is_empty() { DEFAULT_PARTS } else { s }
    };
    let out = run_json(eng, seconds, paced, pts);
    CString::new(out).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn gpb_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

// ---- JNI for Android ----

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_google_aetherux_gamebench_BenchBridge_nativeRun<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    engine: jni::objects::JString<'local>,
    seconds: jni::sys::jlong,
    paced: jni::sys::jboolean,
    parts: jni::objects::JString<'local>,
) -> jni::sys::jstring {
    let eng: String = env
        .get_string(&engine)
        .map(Into::into)
        .unwrap_or_else(|_| "boa".to_string());
    let pts: String = env
        .get_string(&parts)
        .map(Into::into)
        .unwrap_or_else(|_| DEFAULT_PARTS.to_string());
    let pts_ref = if pts.is_empty() { DEFAULT_PARTS } else { &pts };
    let json = run_json(&eng, seconds.max(2) as u64, paced != 0, pts_ref);
    env.new_string(json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
