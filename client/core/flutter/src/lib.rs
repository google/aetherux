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

//! Flutter `dart:ffi` dynamic-library wrapper over `aether_client_core_c_abi`.
//!
//! Keeps all Dart VM Dynamic Linking API (`Dart_InitializeApiDL` /
//! `Dart_PostCObject`) symbols isolated inside `client/core/flutter/` so
//! `core/` remains 100% free of Dart or Flutter runtime symbols.
//!
//! # Async `StateStore` Port Protocol
//! [`c_aether_flutter_state_store_subscribe_port`] registers a listener on a
//! `StateStore` handle and posts each `(key, value)` mutation to a Dart
//! `SendPort.nativePort` via `Dart_PostCObject` as a `Uint8List`
//! (`Dart_CObject_kTypedData` / `Dart_TypedData_kUint8`) framed as:
//! ```text
//! [key_len: u32 little-endian][key_utf8_bytes][val_utf8_bytes]
//! ```
//! Using byte-typed `Dart_CObject_kTypedData` preserves interior NUL bytes
//! (such as `EVAL_VERSION_TOKEN_PREFIX = "\0__aether_eval_v"`) and avoids C
//! string allocation or `Dart_CObject` child-pointer graph mutation hazards:
//! `Dart_PostCObject` copies `values[0..length]` synchronously before returning
//! and is safe to invoke from any native background thread (such as the Boa JS
//! worker).

use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};

pub extern crate aether_client_core_c_abi;
pub use aether_client_core_c_abi::*;

/// Versioned major ABI number from `dart_version.h` (`DART_API_DL_MAJOR_VERSION`).
const DART_API_DL_MAJOR_VERSION: c_int = 2;

/// `Dart_CObject_Type::Dart_CObject_kTypedData` from `dart_native_api.h`.
const DART_COBJECT_K_TYPED_DATA: i32 = 7;

/// `Dart_TypedData_Type::Dart_TypedData_kUint8` from `dart_api.h`.
const DART_TYPED_DATA_K_UINT8: i32 = 2;

type DartPort = i64;
type DartPostCObjectFn = unsafe extern "C" fn(port_id: DartPort, message: *mut DartCObject) -> bool;
type DartHandleFinalizerFn =
    Option<unsafe extern "C" fn(isolate_callback_data: *mut c_void, peer: *mut c_void)>;

#[repr(C)]
struct DartApiEntry {
    name: *const c_char,
    function: Option<unsafe extern "C" fn()>,
}

#[repr(C)]
struct DartApi {
    major: c_int,
    minor: c_int,
    functions: *const DartApiEntry,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct DartTypedData {
    ty: i32,
    length: isize,
    values: *const u8,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct DartExternalTypedData {
    ty: i32,
    length: isize,
    data: *mut u8,
    peer: *mut c_void,
    callback: DartHandleFinalizerFn,
}

#[repr(C)]
union DartCObjectValue {
    as_bool: bool,
    as_int32: i32,
    as_int64: i64,
    as_double: f64,
    as_string: *const c_char,
    as_typed_data: DartTypedData,
    as_external_typed_data: DartExternalTypedData,
}

#[repr(C)]
struct DartCObject {
    ty: i32,
    value: DartCObjectValue,
}

/// Function pointer for `Dart_PostCObject`, populated once by
/// [`c_aether_flutter_dart_init_dl`]. `0` means uninitialized.
static DART_POST_COBJECT_FN: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn catch_ffi<R>(default: R, f: impl FnOnce() -> R) -> R {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(default)
}

#[inline]
fn load_post_cobject() -> Option<DartPostCObjectFn> {
    let raw = DART_POST_COBJECT_FN.load(Ordering::Acquire);
    if raw == 0 {
        None
    } else {
        // SAFETY: `DART_POST_COBJECT_FN` is only ever written with a valid
        // `Dart_PostCObject` symbol address from `DartApi.functions` (or `0` in tests).
        Some(unsafe { std::mem::transmute::<usize, DartPostCObjectFn>(raw) })
    }
}

/// Initializes the Dart Native API DL table from `NativeApi.initializeApiDLData`.
///
/// Returns `0` on success, `-1` if `data` is null, the major DL version is
/// incompatible, or `"Dart_PostCObject"` is missing from the table.
#[no_mangle]
pub unsafe extern "C" fn c_aether_flutter_dart_init_dl(data: *mut c_void) -> isize {
    catch_ffi(-1, || {
        if data.is_null() {
            return -1;
        }
        let api = &*(data as *const DartApi);
        if api.major != DART_API_DL_MAJOR_VERSION || api.functions.is_null() {
            return -1;
        }

        let mut cursor = api.functions;
        while !(*cursor).name.is_null() {
            let name_bytes = CStr::from_ptr((*cursor).name).to_bytes();
            if name_bytes == b"Dart_PostCObject" {
                let Some(fn_ptr) = (*cursor).function else {
                    return -1;
                };
                DART_POST_COBJECT_FN.store(fn_ptr as usize, Ordering::Release);
                return 0;
            }
            cursor = cursor.add(1);
        }
        -1
    })
}

/// Posts `[key_len: u32 LE][key_bytes][val_bytes]` to `port_id` via
/// `Dart_PostCObject`. Returns `1` if posted, `0` otherwise.
#[inline]
unsafe fn post_state_frame_to_port(port_id: DartPort, key: &[u8], val: &[u8]) -> u8 {
    let Some(post_fn) = load_post_cobject() else {
        return 0;
    };
    let Ok(key_len_u32) = u32::try_from(key.len()) else {
        return 0;
    };
    let Some(total_len) = 4usize.checked_add(key.len()).and_then(|n| n.checked_add(val.len()))
    else {
        return 0;
    };
    let Ok(length_isize) = isize::try_from(total_len) else {
        return 0;
    };

    let mut frame = Vec::with_capacity(total_len);
    frame.extend_from_slice(&key_len_u32.to_le_bytes());
    frame.extend_from_slice(key);
    frame.extend_from_slice(val);

    let mut msg = DartCObject {
        ty: DART_COBJECT_K_TYPED_DATA,
        value: DartCObjectValue {
            as_typed_data: DartTypedData {
                ty: DART_TYPED_DATA_K_UINT8,
                length: length_isize,
                values: frame.as_ptr(),
            },
        },
    };
    u8::from(post_fn(port_id, &mut msg))
}

unsafe extern "C" fn on_dart_port_state_change(
    ctx: *mut c_void,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) {
    catch_ffi((), || {
        if ctx.is_null() {
            return;
        }
        let port_id = *(ctx as *const DartPort);
        let key = if key_ptr.is_null() || key_len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(key_ptr, key_len)
        };
        let val = if val_ptr.is_null() || val_len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(val_ptr, val_len)
        };
        let _ = post_state_frame_to_port(port_id, key, val);
    });
}

unsafe extern "C" fn drop_dart_port_ctx(ctx: *mut c_void) {
    catch_ffi((), || {
        if !ctx.is_null() {
            drop(Box::from_raw(ctx as *mut DartPort));
        }
    });
}

/// Subscribes a Dart `ReceivePort` (`SendPort.nativePort`) to all key/value
/// mutations on `store_ptr`.
///
/// Returns a non-zero listener token removable via
/// [`c_aether_flutter_state_store_unsubscribe_port`], or `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn c_aether_flutter_state_store_subscribe_port(
    store_ptr: i64,
    dart_port: i64,
) -> u64 {
    catch_ffi(0, || {
        if store_ptr == 0 || dart_port == 0 || load_post_cobject().is_none() {
            return 0;
        }
        let ctx = Box::into_raw(Box::new(dart_port)) as *mut c_void;
        let token = aether_client_core_c_abi::c_bridge::c_aether_state_store_add_listener(
            store_ptr,
            ctx,
            Some(on_dart_port_state_change),
            Some(drop_dart_port_ctx),
        );
        if token == 0 {
            // `c_aether_state_store_add_listener` did not take ownership of `ctx`.
            drop(Box::from_raw(ctx as *mut DartPort));
        }
        token
    })
}

/// Unsubscribes a listener token previously returned by
/// [`c_aether_flutter_state_store_subscribe_port`].
#[no_mangle]
pub unsafe extern "C" fn c_aether_flutter_state_store_unsubscribe_port(store_ptr: i64, token: u64) {
    catch_ffi((), || {
        aether_client_core_c_abi::c_bridge::c_aether_state_store_remove_listener(store_ptr, token);
    });
}

/// Linker anchor referencing `c_bridge`, `c_node_tree` (including
/// `c_fast_text_and_scene`), and `entity_arena` so `cdylib` and archive builds
/// retain the full C ABI.
#[no_mangle]
pub extern "C" fn c_aether_flutter_abi_anchor() -> usize {
    (aether_client_core_c_abi::c_bridge::c_aether_viewport_new as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_aot_load_js_bundle as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_aot_run_state_derivation_in_namespace
            as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_viewport_mcp_app_has_embeds as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_viewport_mcp_app_accept as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_mcp_app_resolve_request_url_with_accept
            as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_mcp_app_validate_resolution_with_accept
            as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_mcp_app_check_connect_url as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_viewport_mcp_app_init_guest_store as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_viewport_mcp_app_sync_guest_store as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_state_store_mcp_app_is_connect_allowed
            as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_state_store_mcp_app_drain_guest_requests
            as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_aot_mcp_app_resolve_guest_reply as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_aot_resolve_plugin_result_cursor as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_aot_mcp_app_invoke_guest_teardown as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_viewport_agent_tools_has_tools as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_state_store_append_state_string as usize)
        ^ (aether_client_core_c_abi::c_bridge::c_aether_state_store_apply_push_json_batch as usize)
        ^ (aether_client_core_c_abi::c_node_tree::c_upb_tree_root as usize)
        ^ (aether_client_core_c_abi::c_node_tree::c_aether_install_registered_font_fallback
            as usize)
        ^ (aether_client_core_c_abi::entity_arena::c_entity_arena_put_proto as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    static CAPTURED_MESSAGES: Mutex<Vec<(i64, Vec<u8>)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn mock_post_cobject(port_id: DartPort, message: *mut DartCObject) -> bool {
        if message.is_null() {
            return false;
        }
        let obj = &*message;
        if obj.ty != DART_COBJECT_K_TYPED_DATA {
            return false;
        }
        let td = obj.value.as_typed_data;
        if td.ty != DART_TYPED_DATA_K_UINT8 || td.length < 0 || td.values.is_null() {
            return false;
        }
        let bytes = std::slice::from_raw_parts(td.values, td.length as usize).to_vec();
        CAPTURED_MESSAGES.lock().unwrap_or_else(|e| e.into_inner()).push((port_id, bytes));
        true
    }

    #[test]
    fn dart_dl_init_rejects_null_and_wrong_major_version() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        DART_POST_COBJECT_FN.store(0, Ordering::SeqCst);

        unsafe {
            assert_eq!(c_aether_flutter_dart_init_dl(std::ptr::null_mut()), -1);

            let sentinel = [DartApiEntry { name: std::ptr::null(), function: None }];
            let bad_api = DartApi { major: 99, minor: 0, functions: sentinel.as_ptr() };
            assert_eq!(
                c_aether_flutter_dart_init_dl((&bad_api as *const DartApi) as *mut c_void),
                -1
            );
        }
    }

    #[test]
    fn dart_port_subscription_frames_utf8_and_interior_nul_values() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        CAPTURED_MESSAGES.lock().unwrap_or_else(|e| e.into_inner()).clear();
        DART_POST_COBJECT_FN.store(0, Ordering::SeqCst);

        let entries = [
            DartApiEntry {
                name: c"Dart_PostCObject".as_ptr(),
                function: Some(unsafe {
                    std::mem::transmute::<DartPostCObjectFn, unsafe extern "C" fn()>(
                        mock_post_cobject,
                    )
                }),
            },
            DartApiEntry { name: std::ptr::null(), function: None },
        ];
        let api =
            DartApi { major: DART_API_DL_MAJOR_VERSION, minor: 7, functions: entries.as_ptr() };

        unsafe {
            assert_eq!(c_aether_flutter_dart_init_dl((&api as *const DartApi) as *mut c_void), 0);

            let store = aether_client_core_c_abi::c_bridge::c_aether_state_store_new();
            assert_ne!(store, 0);

            let port_id: i64 = 0x1234_5678_9ABC_DEF0;
            let token = c_aether_flutter_state_store_subscribe_port(store, port_id);
            assert_ne!(token, 0);

            // 1. Standard UTF-8 mutation.
            let key1 = b"greeting";
            let val1 = "hello 🌍".as_bytes();
            aether_client_core_c_abi::c_bridge::c_aether_state_store_set(
                store,
                key1.as_ptr(),
                key1.len(),
                val1.as_ptr(),
                val1.len(),
            );

            // 2. Leading + interior NUL string mutation + JSON push envelope.
            let key2 = b"nul_slot";
            let val2 = b"\x00alpha\x00beta\x00gamma";
            aether_client_core_c_abi::c_bridge::c_aether_state_store_set(
                store,
                key2.as_ptr(),
                key2.len(),
                val2.as_ptr(),
                val2.len(),
            );
            let push_json = br#"{"dynamic_state":{"items":[1,2,3]}}"#;
            aether_client_core_c_abi::c_bridge::c_aether_state_store_apply_push_json(
                store,
                push_json.as_ptr(),
                push_json.len(),
                1,
            );

            c_aether_flutter_state_store_unsubscribe_port(store, token);

            // Mutations after unsubscribe must NOT post to the port.
            aether_client_core_c_abi::c_bridge::c_aether_state_store_set(
                store,
                key1.as_ptr(),
                key1.len(),
                b"after".as_ptr(),
                5,
            );

            aether_client_core_c_abi::c_bridge::c_aether_state_store_free(store);
        }

        let msgs = CAPTURED_MESSAGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert_eq!(msgs.len(), 3);

        let (p0, ref frame0) = msgs[0];
        assert_eq!(p0, 0x1234_5678_9ABC_DEF0);
        let klen0 = u32::from_le_bytes(frame0[0..4].try_into().unwrap()) as usize;
        assert_eq!(&frame0[4..4 + klen0], b"greeting");
        assert_eq!(&frame0[4 + klen0..], "hello 🌍".as_bytes());

        let (p1, ref frame1) = msgs[1];
        assert_eq!(p1, 0x1234_5678_9ABC_DEF0);
        let klen1 = u32::from_le_bytes(frame1[0..4].try_into().unwrap()) as usize;
        assert_eq!(&frame1[4..4 + klen1], b"nul_slot");
        assert_eq!(&frame1[4 + klen1..], b"\x00alpha\x00beta\x00gamma");

        let (p2, ref frame2) = msgs[2];
        assert_eq!(p2, 0x1234_5678_9ABC_DEF0);
        let klen2 = u32::from_le_bytes(frame2[0..4].try_into().unwrap()) as usize;
        assert_eq!(&frame2[4..4 + klen2], b"items");
        assert_eq!(&frame2[4 + klen2..], b"[1,2,3]");
    }

    #[test]
    fn flutter_wrapper_declares_no_panic_sites() {
        let src = include_str!("lib.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        for banned in
            [".unwrap(", ".expect(", "panic!(", "unreachable!(", "todo!(", "unimplemented!("]
        {
            assert!(
                !prod.contains(banned),
                "client/core/flutter/src/lib.rs production code must not contain `{banned}`"
            );
        }
    }
}
