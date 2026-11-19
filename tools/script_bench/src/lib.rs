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

//! What package script engines cost in Boa, on the host or on a phone.
//!
//! The numbers decide the per-module limits a package may declare, whether the
//! core's 4 MiB script thread can run compile jobs, and which 2D kernels the
//! core needs first (`docs/package_script_benchmarks.md`). Run on the host with
//! the `script_bench` binary, on a Pixel 8 through the devtools JNI library.

pub mod stack;
pub mod workloads;

use std::time::Instant;

use serde_json::{json, Value};

use crate::workloads::{
    compile_hosted, compile_hosted_bytes, compile_native, eval_number, load_three_live,
    new_context, Limits, AETHER_EVENT_LIMITS, SCENES, SELECTION_ATTR_5000, THREE_LIVE_LIMITS,
};

/// The core's script worker stack (`core/src/boa_worker.rs`, `stack_size`).
pub const AETHER_SCRIPT_THREAD_STACK_BYTES: usize = 4 * 1024 * 1024;
/// What three-live asks of a host (`engine-requirements.json`,
/// `threading.minNativeStackBytes`).
pub const THREE_LIVE_MIN_STACK_BYTES: usize = 8 * 1024 * 1024;

/// How many times each timed workload runs.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub warmup: usize,
    pub iterations: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self { warmup: 2, iterations: 10 }
    }
}

/// Microsecond timings of one workload.
fn stats(mut samples_us: Vec<f64>) -> Value {
    if samples_us.is_empty() {
        return Value::Null;
    }
    samples_us.sort_by(f64::total_cmp);
    let at = |q: f64| samples_us[((samples_us.len() - 1) as f64 * q).round() as usize];
    json!({
        "n": samples_us.len(),
        "min_us": samples_us[0].round(),
        "p50_us": at(0.5).round(),
        "p90_us": at(0.9).round(),
        "max_us": samples_us[samples_us.len() - 1].round(),
    })
}

/// Runs `f` `warmup` times untimed, then `iterations` times timed. Stops at
/// the first error.
fn time<T>(config: Config, mut f: impl FnMut() -> Result<T, String>) -> Result<Value, String> {
    for _ in 0..config.warmup {
        f()?;
    }
    let mut samples = Vec::with_capacity(config.iterations);
    for _ in 0..config.iterations {
        let started = Instant::now();
        f()?;
        samples.push(started.elapsed().as_secs_f64() * 1e6);
    }
    Ok(stats(samples))
}

fn or_error(result: Result<Value, String>) -> Value {
    result.unwrap_or_else(|e| json!({ "error": e }))
}

/// Whether loading the bundle under `limits` succeeds, and the error if not.
fn bundle_fits(limits: Limits) -> Value {
    let outcome = new_context(limits).and_then(|mut c| load_three_live(&mut c));
    match outcome {
        Ok(()) => json!({ "limits": limits.name, "ok": true }),
        Err(e) => json!({ "limits": limits.name, "ok": false, "error": e }),
    }
}

/// Peak stack of the bundle load plus the first compile of every scene, in a
/// fresh context (cold caches: the deepest a compile job goes).
fn peak_stack() -> Value {
    let (result, bundle_bytes) =
        stack::measure(|| new_context(THREE_LIVE_LIMITS).and_then(|mut c| load_three_live(&mut c)));
    let mut out = json!({
        "bundle_load_bytes": bundle_bytes,
        "bundle_load_ok": result.is_ok(),
    });
    for (name, scene) in SCENES {
        let (result, bytes) = stack::measure(move || {
            let mut c = new_context(THREE_LIVE_LIMITS)?;
            load_three_live(&mut c)?;
            compile_hosted(&mut c, scene)
        });
        out[format!("compile_{name}_bytes")] = json!(bytes);
        if let Err(e) = result {
            out[format!("compile_{name}_error")] = json!(e);
        }
    }
    let (_, selection_bytes) = stack::measure(|| {
        new_context(AETHER_EVENT_LIMITS).and_then(|mut c| eval_number(&mut c, SELECTION_ATTR_5000))
    });
    out["selection_attr_5000_bytes"] = json!(selection_bytes);
    out
}

/// Timings, all on one thread with three-live's minimum stack.
fn timings(config: Config) -> Value {
    stack::run_with_stack(THREE_LIVE_MIN_STACK_BYTES * 2, move || {
        let mut out = json!({});
        out["context_new"] = or_error(time(config, || new_context(THREE_LIVE_LIMITS).map(drop)));
        out["bundle_load_cold"] = or_error(time(config, || {
            let mut c = new_context(THREE_LIVE_LIMITS)?;
            load_three_live(&mut c)
        }));
        out["selection_attr_5000"] = or_error(time(config, || {
            let mut c = new_context(AETHER_EVENT_LIMITS)?;
            eval_number(&mut c, SELECTION_ATTR_5000)
        }));

        let mut scenes = json!({});
        for (name, scene) in SCENES {
            let mut entry = json!({});
            // Hosted: one warm context, as a long-lived package realm would be.
            entry["hosted_js_only"] = or_error(new_context(THREE_LIVE_LIMITS).and_then(|mut c| {
                load_three_live(&mut c)?;
                time(config, || compile_hosted(&mut c, scene))
            }));
            entry["native_three_live"] = or_error(time(config, || compile_native(scene)));
            let hosted = new_context(THREE_LIVE_LIMITS).and_then(|mut c| {
                load_three_live(&mut c)?;
                compile_hosted_bytes(&mut c, scene)
            });
            let native = compile_native(scene);
            entry["glb_bytes_hosted"] = json!(hosted.as_ref().map(Vec::len).ok());
            entry["glb_bytes_native"] = json!(native.as_ref().map(Vec::len).ok());
            entry["glb_identical"] = match (&hosted, &native) {
                (Ok(a), Ok(b)) => json!(a == b),
                _ => Value::Null,
            };
            scenes[name] = entry;
        }
        out["scenes"] = scenes;
        out
    })
}

/// Runs every measurement and returns the report as JSON.
pub fn run(config: Config) -> String {
    android_disable_heap_tagging();
    let report = json!({
        "schema": 1,
        "bundle_source_bytes": workloads::three_live_bundle().len(),
        "aether_script_thread_stack_bytes": AETHER_SCRIPT_THREAD_STACK_BYTES,
        "three_live_min_stack_bytes": THREE_LIVE_MIN_STACK_BYTES,
        "bundle_fits": [bundle_fits(AETHER_EVENT_LIMITS), bundle_fits(THREE_LIVE_LIMITS)],
        "peak_stack": peak_stack(),
        "timings": timings(config),
    });
    serde_json::to_string_pretty(&report).unwrap_or_default()
}

/// Boa NaN-boxes pointers and needs canonical 48-bit heap addresses, but
/// Android 11+ tags heap pointers (ARM64 top-byte-ignore). The core turns the
/// tagging off in its `JNI_OnLoad`; this library may run without the core
/// loaded, so it does the same (`core/src/boa_worker.rs`,
/// `disable_android_heap_pointer_tagging_for_nan_boxing`).
fn android_disable_heap_tagging() {
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    {
        use std::sync::Once;
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            const M_BIONIC_SET_HEAP_TAGGING_LEVEL: std::ffi::c_int = -204;
            extern "C" {
                fn dlsym(
                    handle: *mut std::ffi::c_void,
                    symbol: *const std::ffi::c_char,
                ) -> *mut std::ffi::c_void;
            }
            type MalloptFn =
                unsafe extern "C" fn(std::ffi::c_int, std::ffi::c_int) -> std::ffi::c_int;
            // SAFETY: `RTLD_DEFAULT` is NULL on 64-bit Bionic; `mallopt` is
            // thread-safe and returns 0 when unsupported.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_report_quantiles() {
        let s = stats(vec![5.0, 1.0, 3.0, 2.0, 4.0]);
        assert_eq!(s["n"], 5);
        assert_eq!(s["min_us"], 1.0);
        assert_eq!(s["p50_us"], 3.0);
        assert_eq!(s["max_us"], 5.0);
        assert_eq!(stats(Vec::new()), Value::Null);
    }

    #[test]
    fn hosted_bundle_compiles_a_scene() {
        // On a big stack, as the benchmark runs it (the default test thread is 2 MiB).
        let glb = stack::run_with_stack(THREE_LIVE_MIN_STACK_BYTES, || {
            let mut c = new_context(THREE_LIVE_LIMITS)?;
            load_three_live(&mut c)?;
            compile_hosted(&mut c, SCENES[0].1)
        })
        .expect("hosted compile");
        assert!(glb > 1000, "glb={glb}");
        assert_eq!(bundle_fits(THREE_LIVE_LIMITS)["ok"], true);
    }
}
