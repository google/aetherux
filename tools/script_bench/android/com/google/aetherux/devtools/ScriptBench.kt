/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package com.google.aetherux.devtools

/**
 * What package script engines cost in Boa on this device: bundle load, three-live compiles (hosted
 * vs. native), a D3-style selection pass, and peak native stack.
 *
 * Benchmark builds only: it loads `libaether_script_bench_jni.so`, which apps never ship.
 */
object ScriptBench {
  init {
    System.loadLibrary("aether_script_bench_jni")
  }

  /** Runs every workload [iterations] times (after two warmups) and returns the JSON report. */
  @JvmStatic
  fun run(iterations: Int): String =
    nativeRun(iterations) ?: throw IllegalStateException("the benchmark returned no report")

  @JvmStatic private external fun nativeRun(iterations: Int): String?
}
