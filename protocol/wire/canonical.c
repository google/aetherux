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

// Canonical re-encoding of Aether protocol messages.
//
// upb writes the entries of a `map<>` field in the order of its hash table,
// which follows the insertion sequence, so two equal messages built by
// different code paths -- or by one code path across versions of the compiler
// -- can serialize to different bytes. `kUpb_EncodeOption_Deterministic` sorts
// map entries by key instead and leaves every other byte as upb's default
// encoder emits it: fields in number order, which the C++ runtime does not
// always use. The Rust protobuf runtime does not expose that option, so
// this shim takes the bytes the Rust side already produced, decodes them with
// the C mini tables generated for the same schema, and encodes them again
// deterministically. It only ever sees wire bytes: nothing here depends on how
// the Rust kernel lays a message out in memory.
//
// The output is stable for one build of a binary (the upb guarantee); it is
// not a cross-version canonical form.

#include <stddef.h>

#include "deps/proto/upb_api.h"
#include "protocol/layout.upb_minitable.h"
#include "protocol/repository_bundle.upb_minitable.h"

// Receives the canonical bytes; called at most once per call, before return.
typedef void (*aether_wire_sink)(void* ctx, const char* data, size_t len);

// Return values. Failures carry the upb status in the low byte so the Rust
// side can report it; the high byte says which step failed.
enum {
  AETHER_WIRE_OK = 0,
  AETHER_WIRE_OUT_OF_MEMORY = 1,
  AETHER_WIRE_DECODE_FAILED = 0x100,
  AETHER_WIRE_ENCODE_FAILED = 0x200,
};

static _Thread_local _Alignas(16) char tls_arena_slab[262144];
static _Thread_local int tls_arena_in_use = 0;

typedef struct {
  upb_Arena* arena;
  upb_Message* screen_msg;
  const char* wire_bytes;
  size_t wire_len;
  int uses_tls_slab;
} aether_upb_screen_arena;

aether_upb_screen_arena* aether_wire_arena_decode_ui_screen(const char* in,
                                                             size_t in_len) {
  int uses_tls = 0;
  upb_Arena* arena = NULL;
  if (!tls_arena_in_use) {
    tls_arena_in_use = 1;
    uses_tls = 1;
    arena = upb_Arena_Init(tls_arena_slab, sizeof(tls_arena_slab),
                           &upb_alloc_global);
  } else {
    arena = upb_Arena_New();
  }
  if (arena == NULL) {
    if (uses_tls) tls_arena_in_use = 0;
    return NULL;
  }

  aether_upb_screen_arena* handle = (aether_upb_screen_arena*)upb_Arena_Malloc(
      arena, sizeof(aether_upb_screen_arena));
  if (handle == NULL) {
    upb_Arena_Free(arena);
    if (uses_tls) tls_arena_in_use = 0;
    return NULL;
  }

  upb_Message* msg =
      upb_Message_New(&aetherux__protocol__UIScreen_msg_init, arena);
  if (msg == NULL) {
    upb_Arena_Free(arena);
    if (uses_tls) tls_arena_in_use = 0;
    return NULL;
  }

  upb_DecodeStatus decoded = upb_Decode(
      in, in_len, msg, &aetherux__protocol__UIScreen_msg_init, NULL,
      kUpb_DecodeOption_AliasString, arena);
  if (decoded != kUpb_DecodeStatus_Ok) {
    upb_Arena_Free(arena);
    if (uses_tls) tls_arena_in_use = 0;
    return NULL;
  }

  handle->arena = arena;
  handle->screen_msg = msg;
  handle->wire_bytes = in;
  handle->wire_len = in_len;
  handle->uses_tls_slab = uses_tls;
  return handle;
}

const void* aether_wire_arena_ui_screen_msg(
    const aether_upb_screen_arena* handle) {
  return handle != NULL ? handle->screen_msg : NULL;
}

void aether_wire_arena_free_ui_screen(aether_upb_screen_arena* handle) {
  if (handle != NULL && handle->arena != NULL) {
    int uses_tls = handle->uses_tls_slab;
    upb_Arena_Free(handle->arena);
    if (uses_tls) {
      tls_arena_in_use = 0;
    }
  }
}

// `sink` is an `extern "C" fn` compiled by `rustc`, which does not emit
// Clang's CFI/KCFI/function-sanitizer prologue hash before the entry point.
#if defined(__clang__)
#define AETHER_RUST_CALLBACK_CALLER \
  __attribute__((noinline, no_sanitize("cfi", "kcfi", "function")))
#else
#define AETHER_RUST_CALLBACK_CALLER
#endif

AETHER_RUST_CALLBACK_CALLER static int canonicalize(const upb_MiniTable* table,
                                                    const char* in,
                                                    size_t in_len,
                                                    aether_wire_sink sink,
                                                    void* ctx) {
  int uses_tls = 0;
  upb_Arena* arena = NULL;
  if (!tls_arena_in_use) {
    tls_arena_in_use = 1;
    uses_tls = 1;
    arena = upb_Arena_Init(tls_arena_slab, sizeof(tls_arena_slab),
                           &upb_alloc_global);
  } else {
    arena = upb_Arena_New();
  }
  if (arena == NULL) {
    if (uses_tls) tls_arena_in_use = 0;
    return AETHER_WIRE_OUT_OF_MEMORY;
  }

  int result;
  upb_Message* msg = upb_Message_New(table, arena);
  if (msg == NULL) {
    result = AETHER_WIRE_OUT_OF_MEMORY;
    goto done;
  }

  // Strings may alias `in`: it outlives the arena.
  upb_DecodeStatus decoded = upb_Decode(in, in_len, msg, table, NULL,
                                        kUpb_DecodeOption_AliasString, arena);
  if (decoded != kUpb_DecodeStatus_Ok) {
    result = decoded == kUpb_DecodeStatus_OutOfMemory
                 ? AETHER_WIRE_OUT_OF_MEMORY
                 : AETHER_WIRE_DECODE_FAILED | (int)decoded;
    goto done;
  }

  char* out = NULL;
  size_t out_len = 0;
  upb_EncodeStatus encoded = upb_Encode(
      msg, table, kUpb_EncodeOption_Deterministic, arena, &out, &out_len);
  if (encoded != kUpb_EncodeStatus_Ok) {
    result = encoded == kUpb_EncodeStatus_OutOfMemory
                 ? AETHER_WIRE_OUT_OF_MEMORY
                 : AETHER_WIRE_ENCODE_FAILED | (int)encoded;
    goto done;
  }

  sink(ctx, out, out_len);
  result = AETHER_WIRE_OK;

done:
  upb_Arena_Free(arena);
  if (uses_tls) tls_arena_in_use = 0;
  return result;
}

AETHER_RUST_CALLBACK_CALLER static int encode_deterministic(
    const upb_MiniTable* table, const upb_Message* msg, aether_wire_sink sink,
    void* ctx) {
  int uses_tls = 0;
  char stack_buf[65536];
  upb_Arena* arena = NULL;
  if (!tls_arena_in_use) {
    tls_arena_in_use = 1;
    uses_tls = 1;
    arena = upb_Arena_Init(tls_arena_slab, sizeof(tls_arena_slab),
                           &upb_alloc_global);
  } else {
    arena = upb_Arena_Init(stack_buf, sizeof(stack_buf), &upb_alloc_global);
  }
  if (arena == NULL) {
    if (uses_tls) tls_arena_in_use = 0;
    return AETHER_WIRE_OUT_OF_MEMORY;
  }

  int result;
  char* out = NULL;
  size_t out_len = 0;
  upb_EncodeStatus encoded = upb_Encode(
      msg, table, kUpb_EncodeOption_Deterministic, arena, &out, &out_len);
  if (encoded != kUpb_EncodeStatus_Ok) {
    result = encoded == kUpb_EncodeStatus_OutOfMemory
                 ? AETHER_WIRE_OUT_OF_MEMORY
                 : AETHER_WIRE_ENCODE_FAILED | (int)encoded;
    goto done;
  }

  sink(ctx, out, out_len);
  result = AETHER_WIRE_OK;

done:
  upb_Arena_Free(arena);
  if (uses_tls) tls_arena_in_use = 0;
  return result;
}

AETHER_RUST_CALLBACK_CALLER int aether_wire_canonicalize_ui_screen(
    const char* in, size_t in_len, aether_wire_sink sink, void* ctx) {
  return canonicalize(&aetherux__protocol__UIScreen_msg_init, in, in_len,
                      sink, ctx);
}

AETHER_RUST_CALLBACK_CALLER int aether_wire_canonicalize_repository_bundle(
    const char* in, size_t in_len, aether_wire_sink sink, void* ctx) {
  return canonicalize(&aetherux__protocol__ProtoRepositoryBundle_msg_init, in,
                      in_len, sink, ctx);
}

AETHER_RUST_CALLBACK_CALLER int aether_wire_encode_ui_screen(
    const void* msg, aether_wire_sink sink, void* ctx) {
  return encode_deterministic(&aetherux__protocol__UIScreen_msg_init,
                              (const upb_Message*)msg, sink, ctx);
}

AETHER_RUST_CALLBACK_CALLER int aether_wire_encode_repository_bundle(
    const void* msg, aether_wire_sink sink, void* ctx) {
  return encode_deterministic(
      &aetherux__protocol__ProtoRepositoryBundle_msg_init,
      (const upb_Message*)msg, sink, ctx);
}
