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

// The d3-live kernels as a C ABI v1 kernel table. A JavaScript host binds each
// descriptor's `invoke` as the global `js_global_name` (signature grammar:
// `b` typed array bytes, `f` number, `u8` returns a Uint8Array) in the realm
// that runs d3-live, and frees every returned buffer with
// `d3_live_kernel_free`. The byte formats are documented in chart-accel's
// `wire.rs`.

#ifndef D3_LIVE_KERNELS_H_  // NOLINT(build/header_guard)
#define D3_LIVE_KERNELS_H_

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define D3_LIVE_KERNELS_ABI_VERSION 1u

#define D3_LIVE_KERNEL_OK 0u
#define D3_LIVE_KERNEL_ERR_INVALID_ARG 1u
#define D3_LIVE_KERNEL_ERR_QUOTA_EXCEEDED 2u
#define D3_LIVE_KERNEL_ERR_INTERNAL 3u

typedef struct D3LiveKernelSlice {
  const uint8_t* data;
  size_t len;
} D3LiveKernelSlice;

typedef struct D3LiveKernelBuffer {
  uint8_t* data;
  size_t len;
  size_t capacity;
  uint32_t status;
} D3LiveKernelBuffer;

typedef D3LiveKernelBuffer (*D3LiveKernelInvokeFn)(
    const double* scalars, size_t scalar_count, const D3LiveKernelSlice* slices,
    size_t slice_count);

typedef struct D3LiveKernelDescriptor {
  uint32_t kernel_id;
  const char* name;
  const char* js_global_name;
  const char* signature;
  const void* fn_ptr;
  D3LiveKernelInvokeFn invoke;
} D3LiveKernelDescriptor;

// The ABI version (`D3_LIVE_KERNELS_ABI_VERSION`).
uint32_t d3_live_kernels_abi_version(void);

// The static kernel table; writes its length to `out_count` when non-null.
const D3LiveKernelDescriptor* d3_live_kernels_table(size_t* out_count);

// Frees a buffer a kernel returned.
void d3_live_kernel_free(uint8_t* data, size_t capacity);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // D3_LIVE_KERNELS_H_
