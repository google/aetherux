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

#ifndef AETHER_CONFIG_H_
#define AETHER_CONFIG_H_

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque handle for per-request host state (e.g. tenant context, HTTP request context) */
typedef void AetherRequestHandle;

typedef struct AetherConfigHooks {
  /*
   * Global & Request-Scoped Flag Evaluation.
   * If request_handle is NULL, evaluates global/static configuration.
   * If request_handle is provided, evaluates request-specific experiments (e.g. user variants).
   */
  bool (*is_feature_enabled)(
      const char* feature_name,
      AetherRequestHandle* request_handle,
      void* user_data);

  int64_t (*get_int_flag)(
      const char* flag_name,
      int64_t default_val,
      AetherRequestHandle* request_handle,
      void* user_data);

  /* Telemetry Callbacks (e.g. OpenTelemetry, Prometheus, StatsD) */
  void (*increment_counter)(
      const char* metric_name,
      int64_t count,
      AetherRequestHandle* request_handle,
      void* user_data);

  void (*record_latency_us)(
      const char* metric_name,
      uint64_t latency_us,
      AetherRequestHandle* request_handle,
      void* user_data);

  /* Opaque user pointer for global state */
  void* user_data;
} AetherConfigHooks;

typedef struct AetherEngineOptions {
  AetherConfigHooks config_hooks;
  size_t default_slab_bytes;
  size_t max_slab_bytes;
  bool enable_jit_default;
} AetherEngineOptions;

#ifdef __cplusplus
}
#endif
#endif  /* AETHER_CONFIG_H_ */
