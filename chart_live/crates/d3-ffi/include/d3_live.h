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

/*
 * D3-Live C API: execute D3 v7 chart scripts hermetically to SVG, CL2D (the
 * shared ChartScene binary format), AE2D (Aether's 2D display list), and a JSON
 * report with structured DL* diagnostics, emitted events, and hit regions.
 *
 * Note: Standalone non-Aether Compose and SwiftUI hosts link this library.
 * Aether clients load @aether/d3-live into Aether's single Boa runtime via
 * script_modules and never link this FFI library.
 */

#ifndef D3_LIVE_H_ /* NOLINT(build/header_guard) */
#define D3_LIVE_H_

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Theme flags (low two bits). */
#define D3_LIVE_THEME_LIGHT 0u
#define D3_LIVE_THEME_DARK 1u
#define D3_LIVE_THEME_AUTO 2u

/* Outputs returned by d3_live_result_data. */
#define D3_LIVE_OUTPUT_SVG 0u
#define D3_LIVE_OUTPUT_CL2D 1u
#define D3_LIVE_OUTPUT_AE2D 2u
#define D3_LIVE_OUTPUT_REPORT_JSON 3u

typedef struct D3LiveEngineHandle D3LiveEngineHandle;
typedef struct D3LiveResult D3LiveResult;

/* Allocates a stateful D3-Live engine handle for interactive chart sessions.
 * Free with d3_live_engine_free. Returns NULL on internal init failure. */
D3LiveEngineHandle* d3_live_engine_new(void);

/* Frees an engine handle; NULL is ignored. */
void d3_live_engine_free(D3LiveEngineHandle* engine);

/* Renders UTF-8 D3 script source with optional UTF-8 JSON data using a
 * thread-local warm engine. Free the returned handle with d3_live_result_free.
 */
D3LiveResult* d3_live_render(const uint8_t* code, size_t code_len,
                             const uint8_t* data_json, size_t data_len,
                             uint32_t width, uint32_t height, uint32_t flags);

/* Renders UTF-8 D3 script source on an explicit stateful engine handle. */
D3LiveResult* d3_live_engine_render(D3LiveEngineHandle* engine,
                                    const uint8_t* code, size_t code_len,
                                    const uint8_t* data_json, size_t data_len,
                                    uint32_t width, uint32_t height,
                                    uint32_t flags);

/* Dispatches a UTF-8 JSON InputEvent to a mounted scene on an engine handle. */
D3LiveResult* d3_live_engine_dispatch(D3LiveEngineHandle* engine,
                                      const uint8_t* scene_id,
                                      size_t scene_id_len,
                                      const uint8_t* event_json,
                                      size_t event_json_len);

/* 1 if compiled cleanly, 0 if compilation failed (check REPORT_JSON), -1 for
 * NULL. */
int32_t d3_live_result_ok(const D3LiveResult* result);

/* Returns a pointer to the requested output bytes, valid until
 * d3_live_result_free, writing the byte length to *out_len. */
const uint8_t* d3_live_result_data(const D3LiveResult* result, uint32_t output,
                                   size_t* out_len);

/* Frees a D3LiveResult; NULL is ignored. */
void d3_live_result_free(D3LiveResult* result);

/* Runs a chart-live AI helper: JSON request in, JSON reply out (select,
 * edit_messages, repair_message, extract_code, check_constraints, build_request,
 * parse_response, voice_setup, tool_action). No network calls. Returns a buffer
 * of *out_len bytes to free with d3_live_bytes_free, or NULL. */
uint8_t* d3_live_ai_call(const uint8_t* request, size_t request_len,
                         size_t* out_len);

/* Frees a buffer returned by d3_live_ai_call; NULL is ignored. */
void d3_live_bytes_free(uint8_t* ptr, size_t len);

/* Library version string, NUL-terminated. */
const uint8_t* d3_live_version(void);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* D3_LIVE_H_ */ /* NOLINT(build/header_guard) */
