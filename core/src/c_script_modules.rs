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

//! C-ABI entry points for package script modules (`script_modules.rs`), used
//! by the Apple SDKs. Byte formats are `script_module_wire.rs`; outputs follow
//! the `c_bridge` copy-or-park convention.

use std::ffi::c_void;

use crate::c_bridge::{catch_ffi, move_or_park_bytes, slice_from_raw, str_from_raw};

/// Registers (or replaces) a script module.
///
/// `sources` and `kernel_extensions` are wire string lists; `limits_json` may
/// be empty. Returns `0`, or `-2` with the UTF-8 error written to
/// `(err_out, err_cap)` or parked for `c_aether_read_result_bytes`.
///
/// # Safety
/// Every `(ptr, len)` pair must describe readable memory (or be null/0), and
/// `err_out` must be writable for `err_cap` bytes (or null).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_script_module_register(
    name_ptr: *const u8,
    name_len: usize,
    sources_ptr: *const u8,
    sources_len: usize,
    limits_ptr: *const u8,
    limits_len: usize,
    extensions_ptr: *const u8,
    extensions_len: usize,
    err_out: *mut u8,
    err_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let result = crate::script_modules::register_module_from_wire(
            str_from_raw(name_ptr, name_len),
            slice_from_raw(sources_ptr, sources_len),
            str_from_raw(limits_ptr, limits_len),
            slice_from_raw(extensions_ptr, extensions_len),
        );
        match result {
            Ok(()) => 0,
            Err(e) => {
                let _ = move_or_park_bytes(e.into_bytes(), err_out, err_cap);
                -2
            }
        }
    })
}

/// Unregisters a script module, dropping its realm.
///
/// # Safety
/// `(name_ptr, name_len)` must describe readable memory (or be null/0).
#[no_mangle]
pub unsafe extern "C" fn c_aether_script_module_unregister(name_ptr: *const u8, name_len: usize) {
    catch_ffi((), || crate::script_modules::unregister_module(str_from_raw(name_ptr, name_len)));
}

/// Calls `path(...args)` in module `name` and writes the encoded result (a
/// wire value, or tag `0xFF` and an error) to `(out_buf, buf_cap)`, parking
/// it when it doesn't fit. Returns the result length; `0` only if the call
/// itself panicked. Blocks until the call finishes; don't call it on the main
/// thread.
///
/// # Safety
/// Every `(ptr, len)` pair must describe readable memory (or be null/0), and
/// `out_buf` must be writable for `buf_cap` bytes (or null).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_script_module_call(
    name_ptr: *const u8,
    name_len: usize,
    path_ptr: *const u8,
    path_len: usize,
    args_ptr: *const u8,
    args_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let encoded = crate::script_modules::call_module_from_wire(
            str_from_raw(name_ptr, name_len),
            str_from_raw(path_ptr, path_len),
            slice_from_raw(args_ptr, args_len),
        );
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Registers a native kernel table under `extension` (see
/// `script_modules::register_kernel_table`). Returns the number of kernels
/// bound, or `-2` with the error written or parked like
/// [`c_aether_script_module_register`].
///
/// # Safety
/// `table` must point to `count` kernel descriptors of ABI `abi_version` and
/// `free_fn` to the library's `void (*)(uint8_t*, size_t)` buffer free
/// function, all valid for the life of the process.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_script_register_kernel_table(
    extension_ptr: *const u8,
    extension_len: usize,
    table: *const c_void,
    count: usize,
    abi_version: u32,
    free_fn: *const c_void,
    err_out: *mut u8,
    err_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let extension = str_from_raw(extension_ptr, extension_len);
        // SAFETY: forwarded from the caller.
        let result = unsafe {
            crate::script_modules::register_kernel_table(
                extension,
                table,
                count,
                abi_version,
                free_fn,
            )
        };
        match result {
            Ok(n) => i32::try_from(n).unwrap_or(i32::MAX),
            Err(e) => {
                let _ = move_or_park_bytes(e.into_bytes(), err_out, err_cap);
                -2
            }
        }
    })
}

/// Writes the source paths a bundled script module index
/// (`aether_script_modules.json`) names, as a wire string list, to
/// `(out_buf, buf_cap)` (parked when it doesn't fit). Returns its length, or
/// `0` when the index doesn't parse (an empty list is 4 bytes).
///
/// # Safety
/// `(index_ptr, index_len)` must describe readable memory (or be null/0) and
/// `out_buf` must be writable for `buf_cap` bytes (or null).
#[no_mangle]
pub unsafe extern "C" fn c_aether_script_index_source_paths(
    index_ptr: *const u8,
    index_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        match crate::script_modules::index_source_paths(str_from_raw(index_ptr, index_len)) {
            Ok(paths) => move_or_park_bytes(
                crate::script_module_wire::encode_strings(&paths),
                out_buf,
                buf_cap,
            ),
            Err(_) => 0,
        }
    })
}

/// Registers every module in a bundled index; `contents` is a wire string list
/// of the files [`c_aether_script_index_source_paths`] named, in order.
/// Returns the number of modules registered, or `-2` with the error written or
/// parked like [`c_aether_script_module_register`].
///
/// # Safety
/// Every `(ptr, len)` pair must describe readable memory (or be null/0), and
/// `err_out` must be writable for `err_cap` bytes (or null).
#[no_mangle]
pub unsafe extern "C" fn c_aether_script_register_index(
    index_ptr: *const u8,
    index_len: usize,
    contents_ptr: *const u8,
    contents_len: usize,
    err_out: *mut u8,
    err_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let result =
            crate::script_module_wire::decode_strings(slice_from_raw(contents_ptr, contents_len))
                .and_then(|contents| {
                    crate::script_modules::register_index(
                        str_from_raw(index_ptr, index_len),
                        contents,
                    )
                });
        match result {
            Ok(n) => i32::try_from(n).unwrap_or(i32::MAX),
            Err(e) => {
                let _ = move_or_park_bytes(e.into_bytes(), err_out, err_cap);
                -2
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_module_wire as wire;
    use crate::script_modules::{ModuleArg, ModuleValue};

    fn read_parked(len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        // SAFETY: `out` has `len` writable bytes.
        let n = unsafe { crate::c_bridge::c_aether_read_result_bytes(out.as_mut_ptr(), len) };
        out.truncate(n);
        out
    }

    #[test]
    fn register_call_unregister_over_the_c_abi() {
        let name = "@test/c-abi";
        let sources = wire::encode_strings(&["globalThis.add = (a, b) => a + b;"]);
        let ext = wire::encode_strings::<&str>(&[]);
        // SAFETY: all buffers are valid slices.
        let rc = unsafe {
            c_aether_script_module_register(
                name.as_ptr(),
                name.len(),
                sources.as_ptr(),
                sources.len(),
                std::ptr::null(),
                0,
                ext.as_ptr(),
                ext.len(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(rc, 0);
        let args = wire::encode_args(&[ModuleArg::Number(2.0), ModuleArg::Number(3.0)]);
        let path = "add";
        // A one-byte buffer forces the parked path.
        let mut small = [0u8; 1];
        // SAFETY: all buffers are valid slices.
        let len = unsafe {
            c_aether_script_module_call(
                name.as_ptr(),
                name.len(),
                path.as_ptr(),
                path.len(),
                args.as_ptr(),
                args.len(),
                small.as_mut_ptr(),
                small.len(),
            )
        };
        let result = wire::decode_result(&read_parked(len)).unwrap();
        if cfg!(feature = "boa_scripting") {
            assert_eq!(result, Ok(ModuleValue::Number(5.0)));
        } else {
            assert!(result.is_err());
        }
        // SAFETY: valid slice.
        unsafe { c_aether_script_module_unregister(name.as_ptr(), name.len()) };
        assert!(!crate::script_modules::is_registered(name));
    }

    #[test]
    fn register_reports_errors() {
        let name = "bad name!";
        let mut err = [0u8; 256];
        // SAFETY: all buffers are valid slices.
        let rc = unsafe {
            c_aether_script_module_register(
                name.as_ptr(),
                name.len(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                err.as_mut_ptr(),
                err.len(),
            )
        };
        assert_eq!(rc, -2);
        assert!(String::from_utf8_lossy(&err).contains("invalid module name"));
    }

    #[test]
    fn kernel_table_requires_a_free_function() {
        let ext = "@test/kernels";
        let mut err = [0u8; 256];
        // SAFETY: a null table with count 0 and a null free function.
        let rc = unsafe {
            c_aether_script_register_kernel_table(
                ext.as_ptr(),
                ext.len(),
                std::ptr::null(),
                0,
                1,
                std::ptr::null(),
                err.as_mut_ptr(),
                err.len(),
            )
        };
        assert_eq!(rc, -2);
        assert!(String::from_utf8_lossy(&err).contains("no free function"));
    }

    #[test]
    fn bundled_index_over_the_c_abi() {
        let index = r#"{"version": 1, "modules": [
            {"name": "@test/c-index", "sources": ["aether_script_modules/x_0/0_x.js"]}]}"#;
        let mut out = [0u8; 256];
        // SAFETY: valid slices.
        let len = unsafe {
            c_aether_script_index_source_paths(
                index.as_ptr(),
                index.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(
            wire::decode_strings(&out[..len]).unwrap(),
            vec!["aether_script_modules/x_0/0_x.js"]
        );
        // SAFETY: valid slice; a bad index returns 0.
        assert_eq!(
            unsafe {
                c_aether_script_index_source_paths(b"{".as_ptr(), 1, out.as_mut_ptr(), out.len())
            },
            0
        );
        let contents = wire::encode_strings(&["globalThis.x = 1;"]);
        let mut err = [0u8; 256];
        // SAFETY: valid slices.
        let rc = unsafe {
            c_aether_script_register_index(
                index.as_ptr(),
                index.len(),
                contents.as_ptr(),
                contents.len(),
                err.as_mut_ptr(),
                err.len(),
            )
        };
        assert_eq!(rc, 1, "{}", String::from_utf8_lossy(&err));
        assert!(crate::script_modules::is_registered("@test/c-index"));
        crate::script_modules::unregister_module("@test/c-index");
    }

    #[test]
    fn c_script_modules_declares_no_panic_sites() {
        let src = include_str!("c_script_modules.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        for needle in [".unwrap()", ".expect(", "panic!(", "unreachable!(", "todo!("] {
            assert!(
                !prod.contains(needle),
                "c_script_modules.rs must be panic-free; found `{needle}`"
            );
        }
    }
}
