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

#ifndef AETHER_H_
#define AETHER_H_

#include "aether/aether_status.h"
#include "aether/aether_buffer.h"
#include "aether/aether_config.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque Engine Handle */
typedef struct AetherEngine AetherEngine;

/* Engine Lifecycle */
AetherEngine* aether_engine_create(const AetherEngineOptions* options, AetherStatus* out_status);
void aether_engine_destroy(AetherEngine* engine);

/* Transcoding & Evaluation */
AetherBuffer aether_transcode_screen(
    AetherEngine* engine,
    const char* route,
    const uint8_t* state_proto_data,
    size_t state_proto_len,
    AetherRequestHandle* request_handle,
    AetherStatus* out_status);

/* ========================================================================== */
/* In-Process HostResolver C ABI (aether_host_resolver)                       */
/* ========================================================================== */

typedef struct AetherHostResolver AetherHostResolver;

typedef struct AetherStudyFlag {
  const char* key;
  const char* value;
} AetherStudyFlag;

typedef struct AetherActiveStudy {
  const char* study_id;
  const char* arm;
  const AetherStudyFlag* flags;
  size_t flags_len;
} AetherActiveStudy;

AetherHostResolver* aether_host_resolver_new(void);
void aether_host_resolver_free(AetherHostResolver* resolver);
void aether_host_resolver_clear_cache(AetherHostResolver* resolver);

bool aether_host_resolver_register_bundle(AetherHostResolver* resolver,
                                          const uint8_t* bundle_bytes,
                                          size_t bundle_len,
                                          AetherStatus* out_status);

AetherBuffer aether_host_resolver_resolve_layout(
    const AetherHostResolver* resolver, const char* route,
    const char* client_cached_lfh, const char* live_user_data_json,
    const AetherActiveStudy* studies, size_t studies_len,
    const char* client_bundle_id, const char* target_bundle_id,
    AetherStatus* out_status);

AetherBuffer aether_host_resolver_transcode_layout_response(
    const AetherHostResolver* resolver, const char* route,
    const uint8_t* state_proto_bytes, size_t state_proto_len,
    const AetherActiveStudy* studies, size_t studies_len,
    AetherStatus* out_status);

/* ========================================================================== */
/* In-Process HTTP Server C ABI (aether_server_lib)                           */
/* ========================================================================== */

typedef struct AetherServer AetherServer;

typedef enum AetherServerMode {
  AETHER_SERVER_MODE_DEVELOPMENT = 0,
  AETHER_SERVER_MODE_PRODUCTION = 1
} AetherServerMode;

typedef struct AetherHeader {
  const char* name;
  const char* value;
} AetherHeader;

typedef struct AetherHttpRequest {
  const char* method;
  const char* uri;
  const AetherHeader* headers;
  size_t headers_len;
  const uint8_t* body;
  size_t body_len;
} AetherHttpRequest;

typedef struct AetherHttpResponse {
  uint16_t status;
  AetherHeader* headers;
  size_t headers_len;
  uint8_t* body;
  size_t body_len;
} AetherHttpResponse;

typedef struct AetherProvidedLayout {
  uint8_t* screen_bytes;
  size_t screen_len;
  char* cache_key;
  void* context;
  void (*free_fn)(void* context, uint8_t* screen_bytes, size_t screen_len,
                  char* cache_key);
} AetherProvidedLayout;

typedef struct AetherLayoutProviderVTable {
  void* user_data;
  bool (*layout_fn)(void* user_data, const char* route,
                    const AetherHttpRequest* request,
                    AetherProvidedLayout* out_layout);
  void (*release_fn)(void* user_data);
} AetherLayoutProviderVTable;

AetherServer* aether_server_new(
    const char* app_root, AetherServerMode mode,
    const AetherLayoutProviderVTable* provider_vtable);
void aether_server_free(AetherServer* server);

AetherHttpResponse* aether_server_handle(const AetherServer* server,
                                         const AetherHttpRequest* request);
void aether_server_response_free(AetherHttpResponse* response);

ptrdiff_t aether_server_publish(const AetherServer* server, const char* channel,
                                const uint8_t* payload, size_t payload_len);

char* aether_server_web_patches(const AetherServer* server, const char* route,
                                const uint8_t* tree_patches_ptr,
                                size_t tree_patches_len);
char* aether_server_last_report(void);
void aether_server_free_string(char* ptr);

#ifdef __cplusplus
}
#endif
#endif  /* AETHER_H_ */
