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

#ifndef AETHER_STATUS_H_
#define AETHER_STATUS_H_

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum AetherStatusCode {
  AETHER_OK = 0,
  AETHER_CANCELLED = 1,
  AETHER_UNKNOWN = 2,
  AETHER_INVALID_ARGUMENT = 3,
  AETHER_DEADLINE_EXCEEDED = 4,
  AETHER_NOT_FOUND = 5,
  AETHER_ALREADY_EXISTS = 6,
  AETHER_PERMISSION_DENIED = 7,
  AETHER_RESOURCE_EXHAUSTED = 8,
  AETHER_FAILED_PRECONDITION = 9,
  AETHER_ABORTED = 10,
  AETHER_OUT_OF_RANGE = 11,
  AETHER_UNIMPLEMENTED = 12,
  AETHER_INTERNAL = 13,
  AETHER_UNAVAILABLE = 14,
  AETHER_DATA_LOSS = 15
} AetherStatusCode;

typedef struct AetherStatus {
  AetherStatusCode code;
  const char* message;       /* Null-terminated UTF-8 string */
  size_t message_len;
  void (*free_fn)(const char* message, size_t len); /* Null for static constants */
} AetherStatus;

inline bool aether_status_is_ok(const AetherStatus* status) {
  return status == NULL || status->code == AETHER_OK;
}

inline void aether_status_free(AetherStatus* status) {
  if (status != NULL && status->free_fn != NULL && status->message != NULL) {
    status->free_fn(status->message, status->message_len);
    status->message = NULL;
    status->message_len = 0;
  }
}

#ifdef __cplusplus
}
#endif
#endif  /* AETHER_STATUS_H_ */
