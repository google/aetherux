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

//! The d3-live kernels (`chart-accel`'s [`wire`] entry points: Delaunay,
//! contours, and bit-exact `d3-force` ticks) as a C ABI v1
//! kernel table (`include/d3_live_kernels.h`): a static table of descriptors,
//! each naming a JS global, a signature and one generic
//! `invoke(scalars, slices) -> buffer` entry point, plus a function that frees
//! returned buffers. A JavaScript host that implements the ABI binds each
//! kernel as a global in the realm that runs `d3-live`; this library has no JS
//! engine in it.

use std::ffi::{c_char, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};

use chart_live_accel::wire::{self, WireError};

/// The kernel ABI version this library implements.
pub const ABI_VERSION: u32 = 1;

const STATUS_OK: u32 = 0;
const STATUS_INTERNAL: u32 = 3;

/// A borrowed byte slice passed to a kernel.
#[repr(C)]
pub struct KernelSlice {
    pub data: *const u8,
    pub len: usize,
}

/// A buffer a kernel returns; freed with [`d3_live_kernel_free`].
#[repr(C)]
pub struct KernelBuffer {
    pub data: *mut u8,
    pub len: usize,
    pub capacity: usize,
    pub status: u32,
}

/// The generic entry point of every kernel.
pub type KernelInvokeFn = unsafe extern "C" fn(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
) -> KernelBuffer;

/// One table entry.
#[repr(C)]
pub struct KernelDescriptor {
    pub kernel_id: u32,
    pub name: *const c_char,
    pub js_global_name: *const c_char,
    pub signature: *const c_char,
    pub fn_ptr: *const c_void,
    pub invoke: KernelInvokeFn,
}

struct Table([KernelDescriptor; 3]);

// SAFETY: the table holds only static strings and function pointers.
unsafe impl Sync for Table {}

static TABLE: Table = Table([
    KernelDescriptor {
        kernel_id: 1,
        name: c"delaunay".as_ptr(),
        js_global_name: c"__d3_live_delaunay__".as_ptr(),
        signature: c"(b)->u8".as_ptr(),
        fn_ptr: std::ptr::null(),
        invoke: invoke_delaunay,
    },
    KernelDescriptor {
        kernel_id: 2,
        name: c"contours".as_ptr(),
        js_global_name: c"__d3_live_contours__".as_ptr(),
        signature: c"(b,f,f,b)->u8".as_ptr(),
        fn_ptr: std::ptr::null(),
        invoke: invoke_contours,
    },
    KernelDescriptor {
        kernel_id: 3,
        name: c"force".as_ptr(),
        js_global_name: c"__d3_live_force__".as_ptr(),
        signature: c"(b,b)->u8".as_ptr(),
        fn_ptr: std::ptr::null(),
        invoke: invoke_force,
    },
]);

/// The ABI version ([`ABI_VERSION`]).
#[no_mangle]
pub extern "C" fn d3_live_kernels_abi_version() -> u32 {
    ABI_VERSION
}

/// The kernel table; writes its length to `out_count` when non-null.
///
/// # Safety
///
/// `out_count` must be null or point to writable memory for a `usize`.
#[no_mangle]
pub unsafe extern "C" fn d3_live_kernels_table(out_count: *mut usize) -> *const KernelDescriptor {
    if !out_count.is_null() {
        // SAFETY: the caller guarantees `out_count` is writable.
        unsafe { *out_count = TABLE.0.len() };
    }
    TABLE.0.as_ptr()
}

/// Frees a buffer a kernel returned.
///
/// # Safety
///
/// `data` and `capacity` must come from one [`KernelBuffer`] this library
/// returned, freed once.
#[no_mangle]
pub unsafe extern "C" fn d3_live_kernel_free(data: *mut u8, capacity: usize) {
    if !data.is_null() {
        // SAFETY: `data` is a leaked `Box<[u8]>` of `capacity` bytes (`into_buffer`).
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, capacity)) });
    }
}

fn into_buffer(result: Result<Vec<u8>, WireError>) -> KernelBuffer {
    match result {
        Ok(bytes) => {
            let mut boxed = bytes.into_boxed_slice();
            let len = boxed.len();
            let data = if len == 0 { std::ptr::null_mut() } else { boxed.as_mut_ptr() };
            std::mem::forget(boxed);
            KernelBuffer { data, len, capacity: len, status: STATUS_OK }
        }
        Err(e) => error_buffer(e.status()),
    }
}

fn error_buffer(status: u32) -> KernelBuffer {
    KernelBuffer { data: std::ptr::null_mut(), len: 0, capacity: 0, status }
}

/// Runs `f` over the call's scalars and slices, turning panics and arity
/// mismatches into error statuses.
///
/// # Safety
///
/// `scalars` must point to `scalar_count` numbers and `slices` to
/// `slice_count` slices, each pointing to `len` readable bytes (or null when
/// the count or length is 0).
unsafe fn call(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
    arity: (usize, usize),
    f: impl FnOnce(&[f64], &[&[u8]]) -> Result<Vec<u8>, WireError>,
) -> KernelBuffer {
    if (scalar_count, slice_count) != arity {
        return error_buffer(WireError::InvalidArgument(String::new()).status());
    }
    let scalars: &[f64] = if scalar_count == 0 || scalars.is_null() {
        &[]
    } else {
        // SAFETY: the caller guarantees `scalar_count` numbers at `scalars`.
        unsafe { std::slice::from_raw_parts(scalars, scalar_count) }
    };
    let raw: &[KernelSlice] = if slice_count == 0 || slices.is_null() {
        &[]
    } else {
        // SAFETY: the caller guarantees `slice_count` slices at `slices`.
        unsafe { std::slice::from_raw_parts(slices, slice_count) }
    };
    let slices: Vec<&[u8]> = raw
        .iter()
        .map(|s| {
            if s.len == 0 || s.data.is_null() {
                &[][..]
            } else {
                // SAFETY: the caller guarantees `len` readable bytes at `data`.
                unsafe { std::slice::from_raw_parts(s.data, s.len) }
            }
        })
        .collect();
    match catch_unwind(AssertUnwindSafe(|| f(scalars, &slices))) {
        Ok(result) => into_buffer(result),
        Err(_) => error_buffer(STATUS_INTERNAL),
    }
}

unsafe extern "C" fn invoke_delaunay(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
) -> KernelBuffer {
    // SAFETY: forwarded from the host, which follows the ABI.
    unsafe {
        call(scalars, scalar_count, slices, slice_count, (0, 1), |_, s| wire::delaunay_wire(s[0]))
    }
}

unsafe extern "C" fn invoke_contours(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
) -> KernelBuffer {
    // SAFETY: forwarded from the host, which follows the ABI.
    unsafe {
        call(scalars, scalar_count, slices, slice_count, (2, 2), |n, s| {
            wire::contours_wire(s[0], n[0], n[1], s[1])
        })
    }
}

unsafe extern "C" fn invoke_force(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
) -> KernelBuffer {
    // SAFETY: forwarded from the host, which follows the ABI.
    unsafe {
        call(scalars, scalar_count, slices, slice_count, (0, 2), |_, s| wire::force_wire(s[0], s[1]))
    }
}

/// The table's `(name, js_global_name, signature)` triples, for tests and tools.
pub fn describe() -> Vec<(String, String, String)> {
    let text = |p: *const c_char| {
        // SAFETY: descriptor strings are NUL-terminated statics.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    };
    TABLE.0.iter().map(|d| (text(d.name), text(d.js_global_name), text(d.signature))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f64_bytes(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_ne_bytes()).collect()
    }

    fn take(buffer: KernelBuffer) -> (u32, Vec<u8>) {
        let bytes = if buffer.data.is_null() {
            Vec::new()
        } else {
            // SAFETY: a returned buffer holds `len` bytes at `data`.
            unsafe { std::slice::from_raw_parts(buffer.data, buffer.len) }.to_vec()
        };
        // SAFETY: freed once, from this library.
        unsafe { d3_live_kernel_free(buffer.data, buffer.capacity) };
        (buffer.status, bytes)
    }

    #[test]
    fn table_names_match_the_wire_module() {
        assert_eq!(d3_live_kernels_abi_version(), 1);
        let mut n = 0;
        // SAFETY: `n` is writable.
        let table = unsafe { d3_live_kernels_table(&mut n) };
        assert!(!table.is_null());
        assert_eq!(n, 3);
        assert_eq!(
            describe(),
            vec![
                (
                    "delaunay".to_string(),
                    wire::DELAUNAY_GLOBAL.to_string(),
                    wire::DELAUNAY_SIGNATURE.to_string()
                ),
                (
                    "contours".to_string(),
                    wire::CONTOURS_GLOBAL.to_string(),
                    wire::CONTOURS_SIGNATURE.to_string()
                ),
                (
                    "force".to_string(),
                    wire::FORCE_GLOBAL.to_string(),
                    wire::FORCE_SIGNATURE.to_string()
                ),
            ]
        );
    }

    #[test]
    fn invokes_kernels_through_the_abi() {
        let coords = f64_bytes(&[0.0, 0.0, 4.0, 0.0, 0.0, 3.0]);
        let slices = [KernelSlice { data: coords.as_ptr(), len: coords.len() }];
        // SAFETY: valid scalars and slices.
        let (status, bytes) =
            take(unsafe { (TABLE.0[0].invoke)(std::ptr::null(), 0, slices.as_ptr(), 1) });
        assert_eq!(status, 0);
        assert_eq!(bytes, wire::delaunay_wire(&coords).unwrap());

        let grid = f64_bytes(&[0.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0]);
        let thresholds = f64_bytes(&[1.0]);
        let slices = [
            KernelSlice { data: grid.as_ptr(), len: grid.len() },
            KernelSlice { data: thresholds.as_ptr(), len: thresholds.len() },
        ];
        let scalars = [3.0, 3.0];
        // SAFETY: valid scalars and slices.
        let (status, bytes) =
            take(unsafe { (TABLE.0[1].invoke)(scalars.as_ptr(), 2, slices.as_ptr(), 2) });
        assert_eq!(status, 0);
        assert_eq!(bytes, wire::contours_wire(&grid, 3.0, 3.0, &thresholds).unwrap());

        let nan = f64::NAN;
        let nodes = f64_bytes(&[0.0, 0.0, 0.0, 0.0, nan, nan, 1.0, 0.0, 0.0, 0.0, nan, nan]);
        // One tick-config header, then a many-body force with two per-node strengths.
        let config = f64_bytes(&[
            1.0,
            5.0,
            1.0,
            0.0,
            0.0228,
            0.6,
            1.0,
            1.0,
            2.0,
            0.81,
            1.0,
            f64::INFINITY,
            -30.0,
            -30.0,
        ]);
        let slices = [
            KernelSlice { data: nodes.as_ptr(), len: nodes.len() },
            KernelSlice { data: config.as_ptr(), len: config.len() },
        ];
        // SAFETY: valid slices.
        let (status, bytes) =
            take(unsafe { (TABLE.0[2].invoke)(std::ptr::null(), 0, slices.as_ptr(), 2) });
        assert_eq!(status, 0);
        assert_eq!(bytes, wire::force_wire(&nodes, &config).unwrap());
    }

    #[test]
    fn reports_bad_calls_as_statuses() {
        // Wrong arity.
        // SAFETY: zero counts with null pointers.
        let (status, bytes) =
            take(unsafe { (TABLE.0[0].invoke)(std::ptr::null(), 0, std::ptr::null(), 0) });
        assert_eq!((status, bytes.len()), (1, 0));
        // Malformed bytes.
        let odd = [0u8; 7];
        let slices = [KernelSlice { data: odd.as_ptr(), len: odd.len() }];
        // SAFETY: valid slices.
        let (status, _) =
            take(unsafe { (TABLE.0[0].invoke)(std::ptr::null(), 0, slices.as_ptr(), 1) });
        assert_eq!(status, 1);
    }
}
