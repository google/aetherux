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

#ifndef AETHER_BUFFER_H_
#define AETHER_BUFFER_H_

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct AetherBuffer {
  const uint8_t* data;
  size_t size;
  void* context;
  void (*free_fn)(void* context, const uint8_t* data, size_t size);
} AetherBuffer;

inline void aether_buffer_release(AetherBuffer* buffer) {
  if (buffer != NULL && buffer->free_fn != NULL && buffer->data != NULL) {
    buffer->free_fn(buffer->context, buffer->data, buffer->size);
    buffer->data = NULL;
    buffer->size = 0;
    buffer->context = NULL;
  }
}

#ifdef __cplusplus
}
#endif
#endif  /* AETHER_BUFFER_H_ */
