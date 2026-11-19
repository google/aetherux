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

//! `libaether_script_bench_jni.so`: the package script benchmark for a device
//! test process (`com.google.aetherux.devtools.ScriptBench`).

use jni::objects::JClass;
use jni::sys::{jint, jstring};
use jni::JNIEnv;

/// Runs the benchmark with `iterations` timed runs per workload and returns
/// the JSON report.
#[no_mangle]
pub extern "system" fn Java_com_google_aetherux_devtools_ScriptBench_nativeRun<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    iterations: jint,
) -> jstring {
    let config = aether_script_bench::Config {
        warmup: 2,
        iterations: usize::try_from(iterations).unwrap_or(1).max(1),
    };
    let report = std::panic::catch_unwind(|| aether_script_bench::run(config))
        .unwrap_or_else(|_| r#"{"error":"benchmark panicked"}"#.to_string());
    env.new_string(report).map_or(std::ptr::null_mut(), |s| s.into_raw())
}
