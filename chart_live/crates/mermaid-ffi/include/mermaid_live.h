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
 * Mermaid-Live C API: render Mermaid source to SVG, CL2D (the chart canvas
 * format), AE2D (Aether's display list) and a JSON report with diagnostics and
 * hit targets.
 *
 *   MermaidLiveResult *r = mermaid_live_render(code, len,
 * MERMAID_LIVE_THEME_DARK); size_t n = 0; const uint8_t *svg =
 * mermaid_live_result_data(r, MERMAID_LIVE_OUTPUT_SVG, &n);
 *   ...
 *   mermaid_live_result_free(r);
 *
 * Every function catches internal errors and returns NULL (or -1) instead of
 * aborting.
 */

#ifndef MERMAID_LIVE_H_
#define MERMAID_LIVE_H_

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Flags: the low two bits pick the theme. */
#define MERMAID_LIVE_THEME_LIGHT 0u
#define MERMAID_LIVE_THEME_DARK 1u
/* Light colors written as var(--mermaid-*, <light>) so the host can re-theme
 * them. */
#define MERMAID_LIVE_THEME_CSS_VARS 2u
/* The source is a prefix of a diagram still arriving (from a model, say). */
#define MERMAID_LIVE_STREAMING (1u << 4)
/* Also report flowchart edges, state transitions and class / ER relationships
 * as "edge" hit targets (with "from" and "to"). */
#define MERMAID_LIVE_EDGE_HITS (1u << 5)

/* Outputs of mermaid_live_result_data. */
#define MERMAID_LIVE_OUTPUT_SVG 0u
#define MERMAID_LIVE_OUTPUT_CL2D 1u
#define MERMAID_LIVE_OUTPUT_AE2D 2u
#define MERMAID_LIVE_OUTPUT_REPORT_JSON 3u

typedef struct MermaidLiveResult MermaidLiveResult;

/* Renders len bytes of UTF-8 source. NULL if code is NULL with len > 0, or on
 * an internal error. Free with mermaid_live_result_free. */
MermaidLiveResult* mermaid_live_render(const uint8_t* code, size_t len,
                                       uint32_t flags);

/* 1 if drawn, 0 if not (see the report's diagnostics), -1 for NULL. */
int32_t mermaid_live_result_drawn(const MermaidLiveResult* result);

/* The bytes of one output, valid until the result is freed; *out_len gets the
 * length. NULL (length 0) for NULL, an unknown output or an internal error. SVG
 * and JSON are UTF-8 and not NUL-terminated. */
const uint8_t* mermaid_live_result_data(const MermaidLiveResult* result,
                                        uint32_t output, size_t* out_len);

/* Frees a result; NULL is ignored. */
void mermaid_live_result_free(MermaidLiveResult* result);

/* The library version, NUL-terminated. */
const uint8_t* mermaid_live_version(void);

/* For hosts that cannot pass their own memory (the web build): allocate len
 * bytes, write the source, render, then free with the same len. */
uint8_t* mermaid_live_alloc(size_t len);
void mermaid_live_dealloc(uint8_t* ptr, size_t len);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* MERMAID_LIVE_H_ */
