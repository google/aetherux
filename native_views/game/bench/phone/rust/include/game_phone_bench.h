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

// BENCHMARK-ONLY C ABI for running the M0 100-entity + 20-event frame benchmark on iOS/macOS,
// plus forwarding `three-live-sim-core` calls to Swift's JavaScriptCore (JSC) host.

#ifndef GAME_PHONE_BENCH_H
#define GAME_PHONE_BENCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Runs the benchmark for `engine` ("boa" or "quickjs") on a dedicated 8 MiB worker thread
// (measuring full caller->worker->caller thread crossing).
// `parts` may be NULL to default to "drones,balls,events,cos,hud".
// Returns a newly allocated UTF-8 JSON string that the caller must free with `gpb_free_string`.
char* gpb_run_json(const char* engine, uint64_t seconds, bool paced, const char* parts);

// Frees a string returned by `gpb_run_json` or `gpb_sim_inspect_alloc`.
void gpb_free_string(char* ptr);

// ---- Simulation core bridge for Swift JavaScriptCore (JSC) benchmark host ----

int64_t gpb_sim_create(const char* json_utf8, size_t len);
int32_t gpb_sim_advance(int64_t handle, double dt, uint32_t most);
int32_t gpb_sim_buffer_len(int64_t handle);
// Executes a tick using `req` (`[moveX, moveZ, jump, cmdCount, ...cmds]`, length `req_len`).
// Writes compact header+entities+events into `out` (capacity `out_cap`) and returns the number
// of doubles written, or negative on error.
int32_t gpb_sim_tick_compact(
    int64_t handle,
    const double* req,
    size_t req_len,
    double* out,
    size_t out_cap);
// Copies packed poses (12 floats per slot) into `out` (capacity `out_cap` floats).
// Returns the number of floats written, or negative on error.
int32_t gpb_sim_pose_floats(int64_t handle, float* out, size_t out_cap);
int32_t gpb_sim_control(int64_t handle, int32_t action);
void gpb_sim_random_batch(int64_t handle, double* out, size_t count);
double gpb_sim_math(uint32_t function_id, double a, double b);
// Packs `[1u32, text_len, pose_len]` + 7 camera floats + pose floats + UTF-8 text.
// Returns bytes written, or negative on error.
int32_t gpb_sim_pack_frame(
    int64_t handle,
    const double* camera7,
    const uint8_t* text,
    size_t text_len,
    uint8_t* out,
    size_t out_cap);
// Returns a newly allocated UTF-8 JSON string (free with `gpb_free_string`).
char* gpb_sim_inspect_alloc(int64_t handle, const char* req_utf8, size_t req_len);

#ifdef __cplusplus
}
#endif

#endif  // GAME_PHONE_BENCH_H
