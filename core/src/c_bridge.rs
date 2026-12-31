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

//! Generic C-ABI lifecycle, state, AOT expression/script, router, native-asset,
//! and CSS Flexbox solver entry points over the shared Rust core.
//!
//! Together with `c_node_tree` and generated `c_node_accessors`, this module
//! provides a complete, zero-UniFFI, zero-JNI C-ABI surface usable by any
//! C/C++/FFI client runtime. It intentionally contains zero platform-specific
//! or VM-specific symbols.
//!
//! # Handle & Buffer Conventions
//! - Opaque object handles (`viewport_ptr`, `store_ptr`, `engine_ptr`, `router_ptr`, `cache_ptr`)
//!   are `Arc::into_raw(...) as i64` (`0` = null). Every `*_new` returns a `+1` strong count;
//!   `*_retain` increments it and `*_free` decrements it.
//! - Byte/UTF-8 outputs follow a fast one-call pattern: if the result fits in `(out_buf, buf_cap)`,
//!   it is copied directly and its byte length is returned. If `len > buf_cap`, nothing is written
//!   to `out_buf`; instead the bytes are parked in a thread-local buffer retrievable via
//!   [`c_aether_read_result_bytes`] so side-effecting calls never run twice.
//! - Every `extern "C"` function catches panics via `catch_unwind` and contains zero panic sites in
//!   production code.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;

use aether_layout_solver::{Size, WireInput};

use crate::cursor_codec as cc;
use crate::layout_ffi::{
    layout_children, layout_insets, layout_solve_cached, token_generation, GlobalTokens,
    HostFailure, LayoutEnv, MeasureBridge,
};
use crate::proto_cursor::{aether_expr_reads, aether_proto_to_cursor, ProtoCursorKind};
use crate::{
    AetherHostState, AotEngine, LayoutCache, RouteParam, Router, ShellNavigationCommand,
    StateChangeSink, StateStore, StateWriteSource,
};

std::thread_local! {
    static LAST_C_BRIDGE_BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LAST_C_BRIDGE_HANDLES: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
}

#[inline]
pub(crate) fn catch_ffi<R>(default: R, f: impl FnOnce() -> R) -> R {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(default)
}

#[inline]
pub(crate) unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

#[inline]
pub(crate) unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice_from_raw(ptr, len)).unwrap_or("")
}

#[inline]
unsafe fn optional_string_from_raw(ptr: *const u8, len: usize) -> Option<String> {
    if ptr.is_null() {
        None
    } else {
        Some(str_from_raw(ptr, len).to_owned())
    }
}

/// Clones the `Arc<T>` behind a raw `i64` handle without consuming the caller's
/// reference.
#[inline]
unsafe fn clone_arc<T>(ptr: i64) -> Option<Arc<T>> {
    if ptr == 0 {
        return None;
    }
    let raw = ptr as *const T;
    Arc::increment_strong_count(raw);
    Some(Arc::from_raw(raw))
}

#[inline]
unsafe fn retain_arc<T>(ptr: i64) -> i64 {
    if ptr == 0 {
        return 0;
    }
    Arc::increment_strong_count(ptr as *const T);
    ptr
}

#[inline]
unsafe fn release_arc<T>(ptr: i64) {
    if ptr == 0 {
        return;
    }
    Arc::decrement_strong_count(ptr as *const T);
}

/// Copies `bytes` into `(out_buf, buf_cap)` when it fits; otherwise parks a
/// copy in `LAST_C_BRIDGE_BYTES` for [`c_aether_read_result_bytes`]. Returns
/// `bytes.len()`.
#[inline]
unsafe fn copy_or_park_bytes(bytes: &[u8], out_buf: *mut u8, buf_cap: usize) -> usize {
    LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
    let len = bytes.len();
    if len == 0 {
        return 0;
    }
    if !out_buf.is_null() && buf_cap >= len {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
    } else {
        LAST_C_BRIDGE_BYTES.with(|slot| {
            let mut buf = slot.borrow_mut();
            buf.clear();
            buf.extend_from_slice(bytes);
        });
    }
    len
}

/// Same as [`copy_or_park_bytes`] for an owned `Vec<u8>`, moving instead of
/// cloning on overflow.
#[inline]
pub(crate) unsafe fn move_or_park_bytes(bytes: Vec<u8>, out_buf: *mut u8, buf_cap: usize) -> usize {
    LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
    let len = bytes.len();
    if len == 0 {
        return 0;
    }
    if !out_buf.is_null() && buf_cap >= len {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
    } else {
        LAST_C_BRIDGE_BYTES.with(|slot| *slot.borrow_mut() = bytes);
    }
    len
}

#[inline]
unsafe fn write_handles_or_park(handles: Vec<i64>, out_buf: *mut i64, buf_cap: usize) -> i32 {
    LAST_C_BRIDGE_HANDLES.with(|slot| slot.borrow_mut().clear());
    let cap = if out_buf.is_null() { 0 } else { buf_cap };
    let len = handles.len();
    let n = len.min(cap);
    if n > 0 {
        std::ptr::copy_nonoverlapping(handles.as_ptr(), out_buf, n);
    }
    if len > cap {
        LAST_C_BRIDGE_HANDLES.with(|slot| *slot.borrow_mut() = handles);
    }
    i32::try_from(len).unwrap_or(i32::MAX)
}

/// Reads and clears the thread-local byte buffer parked by the most recent
/// `c_aether_*` call whose output exceeded `buf_cap`. Returns the number of
/// bytes copied into `out_buf`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_read_result_bytes(out_buf: *mut u8, buf_cap: usize) -> usize {
    catch_ffi(0, || {
        LAST_C_BRIDGE_BYTES.with(|slot| {
            let mut parked = slot.borrow_mut();
            let len = parked.len();
            if out_buf.is_null() || buf_cap < len {
                return len;
            }
            if len > 0 {
                std::ptr::copy_nonoverlapping(parked.as_ptr(), out_buf, len);
            }
            parked.clear();
            len
        })
    })
}

/// Reads and clears the thread-local `i64` handle buffer parked when a
/// viewport theme/contrast call produced more handles than `buf_cap`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_take_parked_handles(out_buf: *mut i64, buf_cap: usize) -> usize {
    catch_ffi(0, || {
        LAST_C_BRIDGE_HANDLES.with(|slot| {
            let mut parked = slot.borrow_mut();
            if out_buf.is_null() {
                return parked.len();
            }
            let n = parked.len().min(buf_cap);
            if n > 0 {
                std::ptr::copy_nonoverlapping(parked.as_ptr(), out_buf, n);
            }
            if n == parked.len() {
                parked.clear();
            }
            n
        })
    })
}

// =============================================================================
// AetherHostState Lifecycle & Layout Application
// =============================================================================

/// Allocates a new `AetherHostState` (`+1` strong reference). Release with
/// [`c_aether_viewport_free`] or `c_upb_viewport_release`.
#[no_mangle]
pub extern "C" fn c_aether_viewport_new() -> i64 {
    catch_ffi(0, || Arc::into_raw(Arc::new(AetherHostState::new())) as i64)
}

/// Releases one strong reference on `viewport_ptr`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_free(viewport_ptr: i64) {
    catch_ffi((), || release_arc::<AetherHostState>(viewport_ptr));
}

/// Snapshots `viewport_ptr`'s current `UpbNodeTree` into a lightweight new
/// viewport handle (`0` if `viewport_ptr` is null or has no mounted tree).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_snapshot_tree(viewport_ptr: i64) -> i64 {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        if vp.render_tree.load().is_none() {
            return 0;
        }
        Arc::into_raw(Arc::new(vp.snapshot_render_tree())) as i64
    })
}

/// Binds `store_ptr` to `viewport_ptr`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_bind_state_store(viewport_ptr: i64, store_ptr: i64) {
    catch_ffi((), || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return;
        };
        vp.set_state_store(store);
    });
}

/// Binds `cache_ptr` to `viewport_ptr`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_bind_layout_cache(viewport_ptr: i64, cache_ptr: i64) {
    catch_ffi((), || {
        let (Some(vp), Some(cache)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<LayoutCache>(cache_ptr))
        else {
            return;
        };
        vp.set_layout_cache(cache);
    });
}

/// Tags `viewport_ptr` with a native-asset session `scope` (`0` = host scope).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_set_native_asset_scope(viewport_ptr: i64, scope: u64) {
    catch_ffi((), || {
        if let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) {
            vp.set_native_asset_scope(scope);
        }
    });
}

/// Parses and mounts a serialized `LayoutResponse` or bare `UIScreen` onto
/// `viewport_ptr` bound to `store_ptr`.
///
/// Returns `0` on success, `-1` for null handles, or `-2` on parse/protocol
/// error (with the UTF-8 error message written to `(err_out, err_cap)` or
/// parked for [`c_aether_read_result_bytes`]).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_apply_layout(
    viewport_ptr: i64,
    store_ptr: i64,
    bytes_ptr: *const u8,
    bytes_len: usize,
    err_out: *mut u8,
    err_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return -1;
        };
        let bytes = slice_from_raw(bytes_ptr, bytes_len).to_vec();
        match crate::layout_cache::apply_serialized_layout(bytes, vp, store) {
            Ok(()) => {
                LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
                0
            }
            Err(e) => {
                let msg = e.to_string().into_bytes();
                let _ = move_or_park_bytes(msg, err_out, err_cap);
                -2
            }
        }
    })
}

/// Copies the mounted screen's title UTF-8 bytes into `(out_buf, buf_cap)`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_title(
    viewport_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        move_or_park_bytes(vp.get_title().into_bytes(), out_buf, buf_cap)
    })
}

/// Copies the mounted screen's script module source UTF-8 bytes into
/// `(out_buf, buf_cap)`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_script_module(
    viewport_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        move_or_park_bytes(vp.get_script_module().into_bytes(), out_buf, buf_cap)
    })
}

/// Re-bakes color tokens for `dark != 0` on `viewport_ptr` and writes changed
/// node handles to `(out_handles, out_cap)` (overflow parked for
/// [`c_aether_take_parked_handles`]).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_apply_color_scheme(
    viewport_ptr: i64,
    dark: u8,
    out_handles: *mut i64,
    out_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return -1;
        };
        write_handles_or_park(vp.apply_color_scheme(dark != 0), out_handles, out_cap)
    })
}

/// Re-bakes contrast tokens for `high != 0` on `viewport_ptr`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_apply_contrast(
    viewport_ptr: i64,
    high: u8,
    out_handles: *mut i64,
    out_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return -1;
        };
        write_handles_or_park(vp.apply_contrast(high != 0), out_handles, out_cap)
    })
}

/// Makes `viewport_ptr`'s root inherit the text properties in effect for the children of
/// `node_handle` in `parent_viewport_ptr` (`AetherHostState::inherit_text_from`): a lazy view's
/// layout inherits from the lazy view, as on the web. Writes the handles whose style changed
/// (parking overflow like [`c_aether_viewport_apply_contrast`]); `-1` when either viewport is null.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_inherit_text_from(
    viewport_ptr: i64,
    parent_viewport_ptr: i64,
    node_handle: i64,
    out_handles: *mut i64,
    out_cap: usize,
) -> i32 {
    catch_ffi(-1, || {
        let (Some(vp), Some(parent)) = (
            clone_arc::<AetherHostState>(viewport_ptr),
            clone_arc::<AetherHostState>(parent_viewport_ptr),
        ) else {
            return -1;
        };
        write_handles_or_park(vp.inherit_text_from(parent, node_handle), out_handles, out_cap)
    })
}

/// Writes the UTF-8 value of runtime theme variable `key` on `viewport_ptr`
/// (`AetherHostState::get_theme_variable`) using the one-call byte convention. Returns the value's
/// byte length, or `-1` when the variable is unset or the viewport is null.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_get_theme_variable(
    viewport_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> i64 {
    catch_ffi(-1, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return -1;
        };
        match vp.get_theme_variable(str_from_raw(key_ptr, key_len).to_owned()) {
            Some(value) => {
                i64::try_from(copy_or_park_bytes(value.as_bytes(), out_buf, buf_cap)).unwrap_or(-1)
            }
            None => -1,
        }
    })
}

/// Sets runtime theme variable `key` to `value` on `viewport_ptr`
/// (`AetherHostState::set_theme_variable`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_set_theme_variable(
    viewport_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) {
    catch_ffi((), || {
        if let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) {
            vp.set_theme_variable(
                str_from_raw(key_ptr, key_len).to_owned(),
                str_from_raw(val_ptr, val_len).to_owned(),
            );
        }
    });
}

/// Returns `1` when the mounted screen on `viewport_ptr` declares one or more
/// `UIScreen.lifecycle_scopes`, or `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_lifecycle_has_scopes(viewport_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        u8::from(vp.lifecycle_has_scopes())
    })
}

/// Runs one pass of `viewport_ptr`'s `UIScreen.lifecycle_scopes` against
/// `store_ptr` (`AetherHostState::lifecycle_pass`) and writes cursor-encoded
/// transitions (`i32 count`, then `(str scope_id, i32 kind, i32 n, n x Action)`).
/// Returns `0` when all scopes settled.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_lifecycle_pass(
    viewport_ptr: i64,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return 0;
        };
        let encoded = vp.lifecycle_pass(store);
        if encoded.is_empty() {
            return 0;
        }
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Marks all live `UIScreen.lifecycle_scopes` on `viewport_ptr` as unmounted
/// (`AetherHostState::lifecycle_leave`) and writes their deepest-first
/// teardowns in the same cursor format as [`c_aether_viewport_lifecycle_pass`].
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_lifecycle_leave(
    viewport_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        let encoded = vp.lifecycle_leave();
        if encoded.is_empty() {
            return 0;
        }
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

// =============================================================================
// MCP App Embeds (`crate::mcp_apps`) & Agent Tools (`UIScreen.agent_tools`)
// =============================================================================

/// Returns `1` when the mounted screen on `viewport_ptr` declares one or more
/// `UIScreen.mcp_app_embeds` (`AetherHostState::mcp_app_has_embeds`), or `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_has_embeds(viewport_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        u8::from(vp.mcp_app_has_embeds())
    })
}

/// Writes `viewport_ptr`'s `UIScreen.mcp_app_embeds` table (`AetherHostState::mcp_app_embeds`)
/// as cursor bytes (`i32 count`, then `count x { str id, str server, str display_mode }`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_embeds(
    viewport_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        move_or_park_bytes(vp.mcp_app_embeds(), out_buf, buf_cap)
    })
}

/// Evaluates the current `ui://` URI of embed `id` on `viewport_ptr` against `store_ptr`
/// (`AetherHostState::mcp_app_uri`) and writes its UTF-8 bytes (`0` when empty or not a string).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_uri(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        move_or_park_bytes(vp.mcp_app_uri(id, store).into_bytes(), out_buf, buf_cap)
    })
}

/// Writes the actions of embed `id` for `trigger` with `$event` (`event_json`) bound in
/// `Action.row_scope` (`AetherHostState::mcp_app_actions`: `i32 n, n x write_action`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_actions(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    trigger_ptr: *const u8,
    trigger_len: usize,
    event_json_ptr: *const u8,
    event_json_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let trigger = str_from_raw(trigger_ptr, trigger_len).to_owned();
        let event_json = str_from_raw(event_json_ptr, event_json_len).to_owned();
        move_or_park_bytes(vp.mcp_app_actions(id, trigger, event_json), out_buf, buf_cap)
    })
}

/// Resets the SEP-1865 bridge session of embed `id` on `viewport_ptr`
/// (`AetherHostState::mcp_app_reset_session`), writing the `ui/resource-teardown` JSON-RPC request
/// to send to the outgoing document (`0` when the previous session was not ready).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_reset_session(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        move_or_park_bytes(vp.mcp_app_reset_session(id).into_bytes(), out_buf, buf_cap)
    })
}

/// Processes one incoming SEP-1865 JSON-RPC message from embed `id` on `viewport_ptr`
/// (`AetherHostState::mcp_app_handle_message_encoded`) and writes the `BridgeOutcome` cursor bytes:
/// `str reply, i32 n, n x write_action, str tool_call_id, str event, f64 height, str open_url, bool
/// became_ready`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_handle_message(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    message_ptr: *const u8,
    message_len: usize,
    theme_ptr: *const u8,
    theme_len: usize,
    client_version_ptr: *const u8,
    client_version_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let message = str_from_raw(message_ptr, message_len).to_owned();
        let theme = str_from_raw(theme_ptr, theme_len).to_owned();
        let client_version = str_from_raw(client_version_ptr, client_version_len).to_owned();
        let encoded = vp.mcp_app_handle_message_encoded(id, message, theme, client_version);
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Evaluates `tool_call_result_expr` for embed `id` after its `onToolCall` action ran
/// (`AetherHostState::mcp_app_complete_tool_call`) and writes the JSON-RPC reply UTF-8 bytes.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_complete_tool_call(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    store_ptr: i64,
    tool_call_id_ptr: *const u8,
    tool_call_id_len: usize,
    event_json_ptr: *const u8,
    event_json_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let tool_call_id = str_from_raw(tool_call_id_ptr, tool_call_id_len).to_owned();
        let event_json = str_from_raw(event_json_ptr, event_json_len).to_owned();
        let reply = vp.mcp_app_complete_tool_call(id, store, tool_call_id, event_json);
        move_or_park_bytes(reply.into_bytes(), out_buf, buf_cap)
    })
}

/// Writes queued SEP-1865 notifications (`tool-input`, `tool-result`, `host-context-changed`) for
/// a ready embed `id` (`AetherHostState::mcp_app_pending_notifications`: `i32 n, n x str message`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_pending_notifications(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    store_ptr: i64,
    theme_ptr: *const u8,
    theme_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let theme = str_from_raw(theme_ptr, theme_len).to_owned();
        let encoded = vp.mcp_app_pending_notifications(id, store, theme);
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Resolves the `GET /_aether/api/v1/mcp_apps/resolve?...` URL for `uri` and `server` against
/// `base_url` (`mcp_apps::mcp_app_resolve_request_url`); returns `0` when `base_url` is not
/// http(s).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_mcp_app_resolve_request_url(
    base_url_ptr: *const u8,
    base_url_len: usize,
    uri_ptr: *const u8,
    uri_len: usize,
    server_ptr: *const u8,
    server_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let base_url = str_from_raw(base_url_ptr, base_url_len).to_owned();
        let uri = str_from_raw(uri_ptr, uri_len).to_owned();
        let server = str_from_raw(server_ptr, server_len).to_owned();
        let url = crate::mcp_apps::mcp_app_resolve_request_url(base_url, uri, server);
        move_or_park_bytes(url.into_bytes(), out_buf, buf_cap)
    })
}

/// Reads the length header of the next frame of a streamed layout response
/// (`layout_stream::layout_stream_frame_header`) from the first `prefix_len` bytes the client
/// holds (only the first 10 are read): `-1` while the header is incomplete, `-2` when it is
/// malformed, otherwise `(header_len << 32) | payload_len`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_stream_frame_header(
    prefix_ptr: *const u8,
    prefix_len: usize,
) -> i64 {
    catch_ffi(-2, || {
        let prefix = slice_from_raw(prefix_ptr, prefix_len.min(10));
        crate::layout_stream::layout_stream_frame_header_of(prefix)
    })
}

/// Validates a resolver response (`mcp_apps::mcp_app_validate_resolution`) and writes cursor bytes:
/// `bool ok, str url, str html, str allow, str error, str kind`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_mcp_app_validate_resolution(
    body_ptr: *const u8,
    body_len: usize,
    status: i32,
    base_url_ptr: *const u8,
    base_url_len: usize,
    from_host_function: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let body = str_from_raw(body_ptr, body_len).to_owned();
        let base_url = str_from_raw(base_url_ptr, base_url_len).to_owned();
        let encoded = crate::mcp_apps::mcp_app_validate_resolution(
            body,
            status,
            base_url,
            from_host_function != 0,
        );
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Writes the negotiated `accept` query token (`"aether"`, `"html"`, or `"aether,html"`) for embed
/// `id` on `viewport_ptr` (`AetherHostState::mcp_app_accept`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_accept(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        move_or_park_bytes(vp.mcp_app_accept(id).into_bytes(), out_buf, buf_cap)
    })
}

/// Resolves the `GET /_aether/api/v1/mcp_apps/resolve?...&accept=...` URL
/// (`mcp_app_resolve_request_url_with_accept`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_mcp_app_resolve_request_url_with_accept(
    base_url_ptr: *const u8,
    base_url_len: usize,
    uri_ptr: *const u8,
    uri_len: usize,
    server_ptr: *const u8,
    server_len: usize,
    accept_ptr: *const u8,
    accept_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let base_url = str_from_raw(base_url_ptr, base_url_len).to_owned();
        let uri = str_from_raw(uri_ptr, uri_len).to_owned();
        let server = str_from_raw(server_ptr, server_len).to_owned();
        let accept = str_from_raw(accept_ptr, accept_len).to_owned();
        let url =
            crate::mcp_apps::mcp_app_resolve_request_url_with_accept(base_url, uri, server, accept);
        move_or_park_bytes(url.into_bytes(), out_buf, buf_cap)
    })
}

/// Validates a resolver response against `accept` (`mcp_app_validate_resolution_with_accept`) and
/// writes cursor bytes: `bool ok, str format, str url, str html, bytes pb_bytes, str allow, bool
/// trusted, bool prefers_border, i32 domain_count, n x str domain, str error, str kind`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_mcp_app_validate_resolution_with_accept(
    body_ptr: *const u8,
    body_len: usize,
    status: i32,
    base_url_ptr: *const u8,
    base_url_len: usize,
    from_host_function: u8,
    accept_ptr: *const u8,
    accept_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let body = str_from_raw(body_ptr, body_len).to_owned();
        let base_url = str_from_raw(base_url_ptr, base_url_len).to_owned();
        let accept = str_from_raw(accept_ptr, accept_len).to_owned();
        let encoded = crate::mcp_apps::mcp_app_validate_resolution_with_accept(
            body,
            status,
            base_url,
            from_host_function != 0,
            accept,
        );
        move_or_park_bytes(encoded, out_buf, buf_cap)
    })
}

/// Checks `url` against NUL-delimited `connect_domains` (`mcp_app_check_connect_url`, W3C CSP3
/// host-source matching; empty allowlist denies all). Returns `1` when permitted, `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_mcp_app_check_connect_url(
    url_ptr: *const u8,
    url_len: usize,
    domains_nul_ptr: *const u8,
    domains_nul_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let url = str_from_raw(url_ptr, url_len).to_owned();
        let domains: Vec<String> = str_from_raw(domains_nul_ptr, domains_nul_len)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        u8::from(crate::mcp_apps::mcp_app_check_connect_url(url, domains))
    })
}

/// Initializes `guest_store_ptr` as an isolated child store for native `.pb` embed `id` on
/// `viewport_ptr` (`AetherHostState::mcp_app_init_guest_store`). `domains_nul` is NUL-delimited.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_init_guest_store(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    parent_store_ptr: i64,
    guest_store_ptr: i64,
    ns_ptr: *const u8,
    ns_len: usize,
    theme_ptr: *const u8,
    theme_len: usize,
    trusted: u8,
    domains_nul_ptr: *const u8,
    domains_nul_len: usize,
) {
    catch_ffi((), || {
        let (Some(vp), Some(parent_store), Some(guest_store)) = (
            clone_arc::<AetherHostState>(viewport_ptr),
            clone_arc::<StateStore>(parent_store_ptr),
            clone_arc::<StateStore>(guest_store_ptr),
        ) else {
            return;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let ns = str_from_raw(ns_ptr, ns_len).to_owned();
        let theme = str_from_raw(theme_ptr, theme_len).to_owned();
        let domains: Vec<String> = str_from_raw(domains_nul_ptr, domains_nul_len)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        vp.mcp_app_init_guest_store(
            id,
            parent_store,
            guest_store,
            ns,
            theme,
            trusted != 0,
            domains,
        );
    });
}

/// Synchronizes `mcp.input`, `mcp.result`, and `mcp.hostContext` from `parent_store_ptr` / `theme`
/// onto `guest_store_ptr` (`AetherHostState::mcp_app_sync_guest_store`). Returns `1` if any `mcp.*`
/// key changed, `0` otherwise.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_mcp_app_sync_guest_store(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    parent_store_ptr: i64,
    guest_store_ptr: i64,
    theme_ptr: *const u8,
    theme_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let (Some(vp), Some(parent_store), Some(guest_store)) = (
            clone_arc::<AetherHostState>(viewport_ptr),
            clone_arc::<StateStore>(parent_store_ptr),
            clone_arc::<StateStore>(guest_store_ptr),
        ) else {
            return 0;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let theme = str_from_raw(theme_ptr, theme_len).to_owned();
        u8::from(vp.mcp_app_sync_guest_store(id, parent_store, guest_store, theme))
    })
}

/// Returns `1` when the mounted screen on `viewport_ptr` declares one or more
/// `UIScreen.agent_tools` (`AetherHostState::agent_tools_has_tools`), or `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_agent_tools_has_tools(viewport_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(vp) = clone_arc::<AetherHostState>(viewport_ptr) else {
            return 0;
        };
        u8::from(vp.agent_tools_has_tools())
    })
}

/// Writes the JSON array catalog of declared `UIScreen.agent_tools` with their current
/// `available` status evaluated against `store_ptr` (`AetherHostState::agent_tools_catalog`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_viewport_agent_tools_catalog(
    viewport_ptr: i64,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        move_or_park_bytes(vp.agent_tools_catalog(store).into_bytes(), out_buf, buf_cap)
    })
}

/// Prepares an invocation of `name_or_wire` with `wire_args_json` against `store_ptr`
/// (`AetherHostState::agent_tool_prepare_invocation`): remaps wire parameter names to author
/// names, writes `bound_state_key` values, and writes the cursor bytes documented in
/// `agent_tools.rs` (the controls to fill and the bound `on_execute` action).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_agent_tool_prepare_invocation(
    viewport_ptr: i64,
    name_ptr: *const u8,
    name_len: usize,
    args_json_ptr: *const u8,
    args_json_len: usize,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let name = str_from_raw(name_ptr, name_len).to_owned();
        let args = str_from_raw(args_json_ptr, args_json_len).to_owned();
        move_or_park_bytes(vp.agent_tool_prepare_invocation(name, args, store), out_buf, buf_cap)
    })
}

/// Evaluates `result_expr` of `name_or_wire` with `$event` (`event_json`, as the prepared
/// invocation returned it) after `on_execute` ran (`AetherHostState::agent_tool_evaluate_result`)
/// and writes its UTF-8 bytes (`0` when the tool has no result expression).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_agent_tool_evaluate_result(
    viewport_ptr: i64,
    name_ptr: *const u8,
    name_len: usize,
    event_json_ptr: *const u8,
    event_json_len: usize,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let name = str_from_raw(name_ptr, name_len).to_owned();
        let event = str_from_raw(event_json_ptr, event_json_len).to_owned();
        move_or_park_bytes(
            vp.agent_tool_evaluate_result(name, event, store).into_bytes(),
            out_buf,
            buf_cap,
        )
    })
}

/// For a form-linked tool without `auto_submit`, once the user submitted its form
/// (`AetherHostState::agent_tool_submission`): writes `str event_json, str result` (cursor).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_viewport_agent_tool_submission(
    viewport_ptr: i64,
    name_ptr: *const u8,
    name_len: usize,
    event_json_ptr: *const u8,
    event_json_len: usize,
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let (Some(vp), Some(store)) =
            (clone_arc::<AetherHostState>(viewport_ptr), clone_arc::<StateStore>(store_ptr))
        else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        let name = str_from_raw(name_ptr, name_len).to_owned();
        let event = str_from_raw(event_json_ptr, event_json_len).to_owned();
        move_or_park_bytes(vp.agent_tool_submission(name, event, store), out_buf, buf_cap)
    })
}

// =============================================================================
// LayoutCache Lifecycle
// =============================================================================

#[no_mangle]
pub extern "C" fn c_aether_layout_cache_new() -> i64 {
    catch_ffi(0, || Arc::into_raw(Arc::new(LayoutCache::new())) as i64)
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_cache_retain(cache_ptr: i64) -> i64 {
    catch_ffi(0, || retain_arc::<LayoutCache>(cache_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_cache_free(cache_ptr: i64) {
    catch_ffi((), || release_arc::<LayoutCache>(cache_ptr));
}

// =============================================================================
// StateStore & Generic C-ABI Change Sink
// =============================================================================

/// C callback invoked synchronously (without any `StateStore` lock held) on
/// each committed state mutation.
pub type CStateChangeCallback = unsafe extern "C" fn(
    ctx: *mut c_void,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
);

/// Optional C destructor invoked once when the registered listener is removed
/// or the `StateStore` is dropped.
pub type CContextDropCallback = unsafe extern "C" fn(ctx: *mut c_void);

struct CCallbackChangeSink {
    ctx: usize,
    on_change: CStateChangeCallback,
    on_drop: Option<CContextDropCallback>,
}

impl StateChangeSink for CCallbackChangeSink {
    fn on_state_changed(&self, key: String, value: String) {
        let kb = key.as_bytes();
        let vb = value.as_bytes();
        unsafe {
            (self.on_change)(self.ctx as *mut c_void, kb.as_ptr(), kb.len(), vb.as_ptr(), vb.len());
        }
    }
}

impl Drop for CCallbackChangeSink {
    fn drop(&mut self) {
        if let Some(drop_fn) = self.on_drop {
            unsafe {
                drop_fn(self.ctx as *mut c_void);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn c_aether_state_store_new() -> i64 {
    catch_ffi(0, || Arc::into_raw(Arc::new(StateStore::new())) as i64)
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_retain(store_ptr: i64) -> i64 {
    catch_ffi(0, || retain_arc::<StateStore>(store_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_free(store_ptr: i64) {
    catch_ffi((), || release_arc::<StateStore>(store_ptr));
}

/// Reads `key` from `store_ptr`. Returns `-1` when the key is absent, or `>= 0`
/// UTF-8 byte length (copied to `out_buf` if `len <= buf_cap`, else parked for
/// [`c_aether_read_result_bytes`]).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_get(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return -1;
        };
        let key = str_from_raw(key_ptr, key_len).to_owned();
        let val_opt = store.get_state(key.clone()).or_else(|| {
            if key.contains('.') {
                store.get_evaluated_state(&key).and_then(|ev| match ev.as_ref() {
                    crate::ast_evaluator::EvaluatedValue::Null => None,
                    other => Some(other.to_state_string()),
                })
            } else {
                None
            }
        });
        let Some(val) = val_opt else {
            LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
            return -1;
        };
        let len = move_or_park_bytes(val.into_bytes(), out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_set(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        let key = str_from_raw(key_ptr, key_len).to_owned();
        let val = str_from_raw(val_ptr, val_len).to_owned();
        store.set_state(key, val);
    });
}

/// Appends a UTF-8 `chunk` onto `key` in place (`StateStore::append_state_string`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_append_state_string(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    chunk_ptr: *const u8,
    chunk_len: usize,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        if key_ptr.is_null() || key_len == 0 || chunk_ptr.is_null() || chunk_len == 0 {
            return;
        }
        let key = str_from_raw(key_ptr, key_len).to_owned();
        let chunk = str_from_raw(chunk_ptr, chunk_len).to_owned();
        store.append_state_string(key, chunk);
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_remove(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        store.remove_state(str_from_raw(key_ptr, key_len).to_owned());
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_begin_batch(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.begin_batch();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_commit_batch(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.commit_batch();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_set_route_trusted(store_ptr: i64, trusted: u8) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.set_route_trusted(trusted != 0);
        }
    });
}

/// Holds a host event for the screen's script (`StateStore::emit_host_event`).
/// Returns `1` when it was accepted.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_emit_host_event(
    store_ptr: i64,
    type_ptr: *const u8,
    type_len: usize,
    payload_ptr: *const u8,
    payload_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        u8::from(store.emit_host_event(
            str_from_raw(type_ptr, type_len).to_owned(),
            str_from_raw(payload_ptr, payload_len).to_owned(),
        ))
    })
}

/// Refuses host events on a store that belongs to another origin's session
/// (`StateStore::refuse_host_events`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_refuse_host_events(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.refuse_host_events();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_is_route_trusted(store_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        u8::from(store.is_route_trusted())
    })
}

/// Evaluates the route-trust write gate and writes `val` if permitted. Returns
/// `-1` when blocked, or `>= 0` byte length of the effective key written.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_state_store_write_gated(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    source: i32,
    is_trusted: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return -1;
        };
        let key = str_from_raw(key_ptr, key_len).to_owned();
        let val = str_from_raw(val_ptr, val_len).to_owned();
        let src = StateWriteSource::from_i32(source);
        match store.write_gated_state(key, val, src, is_trusted != 0) {
            Some(eff) => {
                let len = move_or_park_bytes(eff.into_bytes(), out_buf, buf_cap);
                isize::try_from(len).unwrap_or(isize::MAX)
            }
            None => -1,
        }
    })
}

/// Pure route-trust write-gate check (`gated_state_key_str`) without mutating a
/// store. Returns `-1` when blocked, or `>= 0` effective key UTF-8 length.
#[no_mangle]
pub unsafe extern "C" fn c_aether_gated_state_key(
    key_ptr: *const u8,
    key_len: usize,
    is_trusted: u8,
    source: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let raw_key = str_from_raw(key_ptr, key_len);
        let src = StateWriteSource::from_i32(source);
        match crate::gated_state_key_str(raw_key, is_trusted != 0, src) {
            Some(eff) => {
                let len = copy_or_park_bytes(eff.as_bytes(), out_buf, buf_cap);
                isize::try_from(len).unwrap_or(isize::MAX)
            }
            None => -1,
        }
    })
}

/// Resolves the state key an interactive control reads (`control_read_key_str`),
/// sandboxing untrusted routes onto `_sandbox:<key>` for non-system keys.
#[no_mangle]
pub unsafe extern "C" fn c_aether_control_read_key(
    key_ptr: *const u8,
    key_len: usize,
    is_trusted: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let raw_key = str_from_raw(key_ptr, key_len);
        let eff = crate::control_read_key_str(raw_key, is_trusted != 0);
        copy_or_park_bytes(eff.as_bytes(), out_buf, buf_cap)
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_purge_sandbox(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.purge_sandbox_state();
        }
    });
}

/// Resets route-scoped state and writes a cursor-encoded string list (`i32 n` +
/// `n` strings) of touched keys.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_reset_route(
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let keys = store.reset_route_state();
        let mut out = Vec::new();
        cc::write_i32(&mut out, i32::try_from(keys.len()).unwrap_or(0));
        for k in &keys {
            cc::write_str(&mut out, k.as_bytes());
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Applies a `SERVER_ACTION` HTTP response body (`apply_server_action_response`).
/// Returns `1` on success, `0` on failure.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_state_store_apply_server_action_response(
    store_ptr: i64,
    content_type_ptr: *const u8,
    content_type_len: usize,
    body_ptr: *const u8,
    body_len: usize,
    target_key_ptr: *const u8,
    target_key_len: usize,
    target_binding_ptr: *const u8,
    target_binding_len: usize,
    is_trusted: u8,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        if body_ptr.is_null() {
            return 0;
        }
        let ct = optional_string_from_raw(content_type_ptr, content_type_len);
        let body = slice_from_raw(body_ptr, body_len).to_vec();
        let tk = optional_string_from_raw(target_key_ptr, target_key_len);
        let tb = optional_string_from_raw(target_binding_ptr, target_binding_len);
        u8::from(store.apply_server_action_response(ct, body, tk, tb, is_trusted != 0).is_ok())
    })
}

/// Applies a JSON push message (`apply_push_message_json`). Returns `1` on
/// success, `0` on error.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_push_json(
    store_ptr: i64,
    json_ptr: *const u8,
    json_len: usize,
    is_trusted: u8,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let body = str_from_raw(json_ptr, json_len).to_owned();
        u8::from(store.apply_push_message_json(body, is_trusted != 0).is_ok())
    })
}

/// Applies a batch of JSON push messages encoded as contiguous `[u32_le byte_len][utf8_bytes]`
/// frames (`apply_push_messages_json`). Returns `1` on success, `0` on error or truncated framing.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_push_json_batch(
    store_ptr: i64,
    buf_ptr: *const u8,
    buf_len: usize,
    is_trusted: u8,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        if buf_len == 0 {
            return 1;
        }
        if buf_ptr.is_null() {
            return 0;
        }
        let raw = slice_from_raw(buf_ptr, buf_len);
        let mut bodies = Vec::new();
        let mut offset = 0usize;
        while offset < raw.len() {
            if raw.len() - offset < 4 {
                return 0;
            }
            let len = u32::from_le_bytes([
                raw[offset],
                raw[offset + 1],
                raw[offset + 2],
                raw[offset + 3],
            ]) as usize;
            offset += 4;
            if raw.len() - offset < len {
                return 0;
            }
            let Ok(text) = std::str::from_utf8(&raw[offset..offset + len]) else {
                return 0;
            };
            bodies.push(text.to_owned());
            offset += len;
        }
        u8::from(store.apply_push_messages_json(bodies, is_trusted != 0).is_ok())
    })
}

/// Clears the bounded notification tap deduplication ring on `store_ptr`
/// (`StateStore::reset_notification_tap_history`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_reset_notification_tap_history(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.reset_notification_tap_history();
        }
    });
}

/// Evaluates a push notification tap (`StateStore::evaluate_notification_tap_internal`)
/// against NUL-delimited `routes_nul` and writes the 8 `NotificationTapOutcome` fields
/// (`[decision, id, route, full_route, params_json, channel, title, body]`) as a
/// cursor-encoded string list (`i32 8` + 8 strings).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_state_store_evaluate_notification_tap(
    store_ptr: i64,
    payload_ptr: *const u8,
    payload_len: usize,
    routes_nul_ptr: *const u8,
    routes_nul_len: usize,
    cold_start: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let payload_json = str_from_raw(payload_ptr, payload_len);
        let allowed_routes: Vec<String> = str_from_raw(routes_nul_ptr, routes_nul_len)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let outcome = store.evaluate_notification_tap_internal(
            payload_json,
            &allowed_routes,
            cold_start != 0,
        );
        let fields = outcome.into_fields();
        let mut out = Vec::new();
        cc::write_i32(&mut out, i32::try_from(fields.len()).unwrap_or(0));
        for f in &fields {
            cc::write_str(&mut out, f.as_bytes());
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Applies a JSON auth snapshot (`StateStore::apply_auth_snapshot_json`,
/// `STATE_SEMANTICS.md` §22). Returns `1` when the active account changed
/// (triggering the account-reset batch and clearing `cache_ptr` if non-zero),
/// `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_auth_snapshot_json(
    store_ptr: i64,
    json_ptr: *const u8,
    json_len: usize,
    cache_ptr: i64,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let snapshot_json = str_from_raw(json_ptr, json_len).to_owned();
        let cache = clone_arc::<LayoutCache>(cache_ptr);
        u8::from(store.apply_auth_snapshot_json(snapshot_json, cache))
    })
}

/// Marks the store signed out after an unrecovered 401 (`StateStore::mark_auth_signed_out`,
/// `STATE_SEMANTICS.md` §22 rule 3).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_mark_auth_signed_out(store_ptr: i64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.mark_auth_signed_out();
        }
    });
}

/// Publishes `sys.notifications.permission` (`"default"` | `"granted"` |
/// `"denied"` | `"provisional"`) and `sys.notifications.registered`
/// (`StateStore::publish_notifications_state_values`, `STATE_SEMANTICS.md` §25).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_publish_notifications_state(
    store_ptr: i64,
    perm_ptr: *const u8,
    perm_len: usize,
    registered: u8,
) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            let perm = str_from_raw(perm_ptr, perm_len).to_owned();
            store.publish_notifications_state_values(perm, registered != 0);
        }
    });
}

/// Renames the pending optimistic entity mutation frame `from` to `to`
/// (`StateStore::rename_entity_mutation`, offline queue `STATE_SEMANTICS.md` §6a).
/// Returns `1` when a frame was renamed, `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_rename_entity_mutation(
    store_ptr: i64,
    from_ptr: *const u8,
    from_len: usize,
    to_ptr: *const u8,
    to_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let from = str_from_raw(from_ptr, from_len).to_owned();
        let to = str_from_raw(to_ptr, to_len).to_owned();
        u8::from(store.rename_entity_mutation(from, to))
    })
}

/// Reads the structured `EvaluatedValue` for `key` serialized as canonical JSON
/// (`-1` when `key` is absent, or `>= 0` UTF-8 byte length).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_get_json(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return -1;
        };
        let key = str_from_raw(key_ptr, key_len);
        let Some(ev) = store.get_evaluated_state(key) else {
            return -1;
        };
        let json = ev.to_json_value().to_string().into_bytes();
        let len = move_or_park_bytes(json, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Parses a JSON value (`json_ptr, json_len`) into `EvaluatedValue` and stores
/// it at `key`. Returns `1` on success, `0` on invalid JSON or null store.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_set_json(
    store_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    json_ptr: *const u8,
    json_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let key = str_from_raw(key_ptr, key_len).to_owned();
        let raw_json = str_from_raw(json_ptr, json_len);
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw_json) else {
            return 0;
        };
        store.set_evaluated_state(key, crate::ast_evaluator::EvaluatedValue::from_json(&parsed));
        1
    })
}

/// Applies a serialized `StateDelta` protobuf (`APPLY_STATE_DELTA` command or
/// host delta). Returns `1` on success, `0` on parse error.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_delta_bytes(
    store_ptr: i64,
    bytes_ptr: *const u8,
    bytes_len: usize,
    source: i32,
    is_trusted: u8,
) -> u8 {
    catch_ffi(0, || {
        use protobuf::Parse as _;
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let Ok(delta) = crate::ProtoStateDelta::parse(slice_from_raw(bytes_ptr, bytes_len)) else {
            return 0;
        };
        store.apply_state_delta_proto_internal(
            &delta,
            Some(StateWriteSource::from_i32(source)),
            is_trusted != 0,
        );
        1
    })
}

/// Registers a `ResourceSpec` (`id`, `append_key`, `cursor_key`) on `store_ptr`
/// so paginated/cursor resource responses merge according to `STATE_SEMANTICS`,
/// preserving existing layout-declared fields (`entity_type`, `fetch_url`,
/// `loading_key`, `error_key`, `tags`) when the resource is already registered.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_state_store_register_resource(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    append_key_ptr: *const u8,
    append_key_len: usize,
    cursor_key_ptr: *const u8,
    cursor_key_len: usize,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let append_key = str_from_raw(append_key_ptr, append_key_len).to_owned();
        let cursor_key = str_from_raw(cursor_key_ptr, cursor_key_len).to_owned();
        let mut spec = store
            .get_resource_spec(&id)
            .unwrap_or_else(|| crate::viewport_state::ResourceSpec { id, ..Default::default() });
        if !append_key.is_empty() {
            spec.append_key = append_key;
        }
        if !cursor_key.is_empty() {
            spec.cursor_key = cursor_key;
        }
        store.register_resource_spec(spec);
    });
}

/// Parses a top-level JSON state object (`json_ptr, json_len`) via
/// `entity_arena::json_response_state_delta` and applies it to `store_ptr`.
/// Untrusted payloads (`is_trusted == 0`) go through the `ServerResponse`
/// route-trust gate, so they can only write inside `sandbox.`. Returns `1` on
/// success, `0` on parse error.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_json_state_delta(
    store_ptr: i64,
    json_ptr: *const u8,
    json_len: usize,
    is_trusted: u8,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let json_str = str_from_raw(json_ptr, json_len);
        let Ok(delta) = crate::entity_arena::json_response_state_delta(json_str) else {
            return 0;
        };
        let trusted = is_trusted != 0;
        let gate_source = if trusted { None } else { Some(StateWriteSource::ServerResponse) };
        store.apply_state_delta_proto_internal(&delta, gate_source, trusted);
        1
    })
}

/// `ResourceSpec.stale_time_ms` of the registered resource `id` (`0` when
/// unknown or unset: always revalidate).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_resource_stale_time_ms(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
) -> u64 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        store.resource_stale_time_ms(str_from_raw(id_ptr, id_len).to_owned())
    })
}

/// Drains the store's committed state changes (`poll_state_changes`) and
/// writes their keys, de-duplicated in first-change order, as a cursor string
/// list (`i32 n` + `n` strings), followed by a second list holding the subset
/// republished under a version token (`EVAL_VERSION_TOKEN_PREFIX`: entity sets
/// and other structured values whose string form does not change with their
/// contents). Hosts that react to changes call this after every native
/// mutation so the queue never grows unbounded.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_poll_changed_keys(
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        if !store.has_pending_state_changes() {
            return 0;
        }
        let mut seen = std::collections::HashSet::new();
        let mut structured_seen = std::collections::HashSet::new();
        let mut keys: Vec<String> = Vec::new();
        let mut structured: Vec<String> = Vec::new();
        for change in store.poll_state_changes() {
            if change.value.starts_with(crate::EVAL_VERSION_TOKEN_PREFIX)
                && structured_seen.insert(change.key.clone())
            {
                structured.push(change.key.clone());
            }
            if seen.insert(change.key.clone()) {
                keys.push(change.key);
            }
        }
        let mut out = Vec::new();
        for list in [&keys, &structured] {
            cc::write_i32(&mut out, i32::try_from(list.len()).unwrap_or(0));
            for k in list {
                cc::write_str(&mut out, k.as_bytes());
            }
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Evaluates and applies a serialized `PatchEntitiesParams` batch
/// (`COMMAND_TYPE_PATCH_ENTITIES`, `StateStore::apply_entity_patches`).
/// Returns the number of patches applied (`0` when refused or invalid).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_apply_entity_patches(
    store_ptr: i64,
    params_ptr: *const u8,
    params_len: usize,
    is_trusted: u8,
) -> u32 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let bytes = slice_from_raw(params_ptr, params_len).to_vec();
        store.apply_entity_patches(bytes, is_trusted != 0)
    })
}

/// The canonical error-key message for a non-2xx HTTP response
/// (`aether_http_error_message`): `HTTP <status> <IANA phrase>`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_http_error_message(
    status: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        move_or_park_bytes(crate::aether_http_error_message(status).into_bytes(), out_buf, buf_cap)
    })
}

/// The canonical error-key message for a failure before any HTTP response
/// (`aether_network_error_message`): `Network error: <kind>`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_network_error_message(
    kind_ptr: *const u8,
    kind_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let kind = str_from_raw(kind_ptr, kind_len).to_owned();
        move_or_park_bytes(crate::aether_network_error_message(kind).into_bytes(), out_buf, buf_cap)
    })
}

/// Returns cursor-encoded string list (`i32 n` + `n` strings) of declarative
/// `Resource` IDs on the mounted screen that should be fetched on mount.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_registered_resource_ids_to_fetch_on_mount(
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let ids = store.registered_resource_ids_to_fetch_on_mount();
        if ids.is_empty() {
            return 0;
        }
        let mut out = Vec::new();
        cc::write_i32(&mut out, i32::try_from(ids.len()).unwrap_or(0));
        for id in &ids {
            cc::write_str(&mut out, id.as_bytes());
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Resolves the effective fetch URL of a registered `Resource` (`-1` when
/// unknown, disabled, or empty; `>= 0` UTF-8 byte length otherwise).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_resolve_registered_resource_url(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return -1;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let Some(url) = store.resolve_registered_resource_url(id) else {
            LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
            return -1;
        };
        let len = move_or_park_bytes(url.into_bytes(), out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Evaluates registered resources that depend on NUL-delimited `keys_nul` and
/// writes a cursor-encoded string list (`i32 n` + `n` strings) of resource IDs
/// whose effective URL changed to a non-empty string.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_resources_to_refetch_for_changed_keys(
    store_ptr: i64,
    keys_nul_ptr: *const u8,
    keys_nul_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let changed_keys: Vec<String> = str_from_raw(keys_nul_ptr, keys_nul_len)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let ids = store.resources_to_refetch_for_changed_keys(changed_keys);
        if ids.is_empty() {
            return 0;
        }
        let mut out = Vec::new();
        cc::write_i32(&mut out, i32::try_from(ids.len()).unwrap_or(0));
        for id in &ids {
            cc::write_str(&mut out, id.as_bytes());
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Returns cursor-encoded string list (`i32 n` + `n` strings) of registered
/// `Resource` IDs matching the invalidation glob `pattern`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_matched_registered_resource_ids(
    store_ptr: i64,
    pattern_ptr: *const u8,
    pattern_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let pattern = str_from_raw(pattern_ptr, pattern_len).to_owned();
        let ids = store.matched_registered_resource_ids(pattern);
        if ids.is_empty() {
            return 0;
        }
        let mut out = Vec::new();
        cc::write_i32(&mut out, i32::try_from(ids.len()).unwrap_or(0));
        for id in &ids {
            cc::write_str(&mut out, id.as_bytes());
        }
        move_or_park_bytes(out, out_buf, buf_cap)
    })
}

/// Marks a registered resource as loading (`is_loading != 0`) or not loading.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_set_resource_loading(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    is_loading: u8,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        store.set_resource_loading(id, is_loading != 0);
    });
}

/// Marks a registered resource as failed with `err_ptr..err_len`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_set_resource_error(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    err_ptr: *const u8,
    err_len: usize,
) {
    catch_ffi((), || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let err = str_from_raw(err_ptr, err_len).to_owned();
        store.set_resource_error(id, err);
    });
}

/// Hydrates a registered entity-set resource from the store's entity arena when
/// already populated (`1` when hydrated, `0` when the caller should fetch).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_hydrate_entity_set_from_arena(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        u8::from(store.hydrate_entity_set_from_arena(id))
    })
}

/// Rolls back the optimistic entity mutation frame `rollback_id`
/// (`StateStore::rollback_entity_mutation`), refreshing every affected entity
/// set and binding. Returns `1` when a frame was restored.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_rollback_entity_mutation(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        u8::from(store.rollback_entity_mutation(id))
    })
}

/// Commits (discards) the optimistic entity mutation frame `rollback_id`
/// (`StateStore::commit_entity_mutation`). Returns `1` when a frame existed.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_commit_entity_mutation(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let id = str_from_raw(id_ptr, id_len).to_owned();
        u8::from(store.commit_entity_mutation(id))
    })
}

/// Applies an HTTP `Resource` response (`application/json` or
/// `application/x-protobuf`). Returns `1` when applied and cacheable, `0` when
/// applied and non-cacheable (e.g. paginated append), or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_state_store_apply_resource_response(
    store_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
    content_type_ptr: *const u8,
    content_type_len: usize,
    body_ptr: *const u8,
    body_len: usize,
    is_trusted: u8,
) -> i32 {
    catch_ffi(-1, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return -1;
        };
        if body_ptr.is_null() {
            return -1;
        }
        let id = str_from_raw(id_ptr, id_len).to_owned();
        let ct = optional_string_from_raw(content_type_ptr, content_type_len);
        let body = slice_from_raw(body_ptr, body_len).to_vec();
        match store.apply_resource_response(id, ct, body, is_trusted != 0) {
            Ok(true) => 1,
            Ok(false) => 0,
            Err(_) => -1,
        }
    })
}

/// Registers a generic C-ABI state-change listener on `store_ptr`. Returns a
/// non-zero listener token (`0` on failure), removable via
/// [`c_aether_state_store_remove_listener`].
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_add_listener(
    store_ptr: i64,
    ctx: *mut c_void,
    on_change: Option<CStateChangeCallback>,
    on_drop: Option<CContextDropCallback>,
) -> u64 {
    catch_ffi(0, || {
        let (Some(store), Some(cb)) = (clone_arc::<StateStore>(store_ptr), on_change) else {
            return 0;
        };
        store.register_change_sink(Box::new(CCallbackChangeSink {
            ctx: ctx as usize,
            on_change: cb,
            on_drop,
        }))
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_remove_listener(store_ptr: i64, token: u64) {
    catch_ffi((), || {
        if let Some(store) = clone_arc::<StateStore>(store_ptr) {
            store.unregister_change_sink(token);
        }
    });
}

/// Returns `1` when `url` is allowed for an outbound network request on `store_ptr`
/// (`StateStore::mcp_app_is_connect_allowed`), or `0` when blocked by untrusted MCP App CSP.
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_mcp_app_is_connect_allowed(
    store_ptr: i64,
    url_ptr: *const u8,
    url_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let url = str_from_raw(url_ptr, url_len).to_owned();
        u8::from(store.mcp_app_is_connect_allowed(url))
    })
}

/// Drains queued `Aether.mcpApp.*` JSON-RPC requests/notifications from a native `.pb` guest
/// store (`StateStore::mcp_app_drain_guest_requests`: `i32 n, n x { str callback_id, str message
/// }`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_state_store_mcp_app_drain_guest_requests(
    store_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return move_or_park_bytes(Vec::new(), out_buf, buf_cap);
        };
        move_or_park_bytes(store.mcp_app_drain_guest_requests(), out_buf, buf_cap)
    })
}

// =============================================================================
// AotEngine & Router
// =============================================================================

#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_engine_new(store_ptr: i64, cache_ptr: i64) -> i64 {
    catch_ffi(0, || {
        let Some(store) = clone_arc::<StateStore>(store_ptr) else {
            return 0;
        };
        let cache = clone_arc::<LayoutCache>(cache_ptr);
        Arc::into_raw(Arc::new(AotEngine::new(store, cache))) as i64
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_engine_retain(engine_ptr: i64) -> i64 {
    catch_ffi(0, || retain_arc::<AotEngine>(engine_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_engine_free(engine_ptr: i64) {
    catch_ffi((), || release_arc::<AotEngine>(engine_ptr));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_update_environment(
    engine_ptr: i64,
    scheme_ptr: *const u8,
    scheme_len: usize,
    font_scale: f64,
    viewport_width: f64,
    viewport_height: f64,
    platform_ptr: *const u8,
    platform_len: usize,
) {
    catch_ffi((), || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return;
        };
        engine.update_environment(
            str_from_raw(scheme_ptr, scheme_len).to_owned(),
            font_scale,
            viewport_width,
            viewport_height,
            str_from_raw(platform_ptr, platform_len).to_owned(),
        );
    });
}

/// Evaluates `ast` in `row_scope` and writes the resulting UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_evaluate_ast(
    engine_ptr: i64,
    ast_ptr: *const u8,
    ast_len: usize,
    scope_ptr: *const u8,
    scope_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return 0;
        };
        let ast = slice_from_raw(ast_ptr, ast_len);
        let scope = slice_from_raw(scope_ptr, scope_len);
        let out = engine.evaluate_ast_in_row_scope(ast, scope);
        move_or_park_bytes(out.into_bytes(), out_buf, buf_cap)
    })
}

/// Evaluates a state-valued expression (`SetStateParams.value_expr`,
/// `optimistic_state`) and writes `EvaluatedStateWrites::to_cursor_bytes()`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_evaluate_state_writes(
    engine_ptr: i64,
    ast_ptr: *const u8,
    ast_len: usize,
    scope_ptr: *const u8,
    scope_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let bytes = if let Some(engine) = clone_arc::<AotEngine>(engine_ptr) {
            let ast = slice_from_raw(ast_ptr, ast_len);
            let scope = slice_from_raw(scope_ptr, scope_len);
            engine
                .evaluate_state_writes_in_scope(ast, crate::row_scope_locals(scope))
                .to_cursor_bytes()
        } else {
            crate::EvaluatedStateWrites::default().to_cursor_bytes()
        };
        move_or_park_bytes(bytes, out_buf, buf_cap)
    })
}

/// Resolves an `Action.commands_ref` expression into `cursor_codec` command-list
/// bytes.
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_resolve_commands_ref(
    engine_ptr: i64,
    ast_ptr: *const u8,
    ast_len: usize,
    scope_ptr: *const u8,
    scope_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return 0;
        };
        let ast = slice_from_raw(ast_ptr, ast_len);
        let scope = slice_from_raw(scope_ptr, scope_len);
        let bytes = engine.resolve_commands_ref_in_scope(ast, crate::row_scope_locals(scope));
        move_or_park_bytes(bytes, out_buf, buf_cap)
    })
}

/// Extends `row_scope` with `name = eval(ast)` (`LET` command).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_row_scope_with_binding(
    engine_ptr: i64,
    scope_ptr: *const u8,
    scope_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    ast_ptr: *const u8,
    ast_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let scope = slice_from_raw(scope_ptr, scope_len);
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return copy_or_park_bytes(scope, out_buf, buf_cap);
        };
        let name = str_from_raw(name_ptr, name_len);
        let ast = slice_from_raw(ast_ptr, ast_len);
        let next = engine.row_scope_with_binding(scope, name, ast);
        move_or_park_bytes(next, out_buf, buf_cap)
    })
}

/// Evaluates `FOR_EACH` row scopes as cursor bytes: `i32 count` followed by
/// `count` length-prefixed byte slices.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_row_scopes_for_each(
    engine_ptr: i64,
    scope_ptr: *const u8,
    scope_len: usize,
    list_ast_ptr: *const u8,
    list_ast_len: usize,
    item_ptr: *const u8,
    item_len: usize,
    index_ptr: *const u8,
    index_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return 0;
        };
        let scope = slice_from_raw(scope_ptr, scope_len);
        let list_ast = slice_from_raw(list_ast_ptr, list_ast_len);
        let item = str_from_raw(item_ptr, item_len);
        let index = str_from_raw(index_ptr, index_len);
        let scopes = engine.row_scopes_for_each(scope, list_ast, item, index);
        let mut buf = Vec::new();
        cc::write_i32(&mut buf, i32::try_from(scopes.len()).unwrap_or(0));
        for s in &scopes {
            cc::write_bytes(&mut buf, s);
        }
        move_or_park_bytes(buf, out_buf, buf_cap)
    })
}

/// Runs the viewport's script module (`run_state_derivation`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_run_state_derivation(engine_ptr: i64, viewport_ptr: i64) {
    catch_ffi((), || {
        let (Some(engine), Some(vp)) =
            (clone_arc::<AotEngine>(engine_ptr), clone_arc::<AetherHostState>(viewport_ptr))
        else {
            return;
        };
        engine.run_state_derivation(vp);
    });
}

/// Runs the viewport's script module (`run_state_derivation_and_flush_in_namespace`) with explicit
/// route `ns`, encoding any queued `ScriptExecutionResponse` plugin calls into UPB cursor bytes
/// (`0` when empty, `-1` on invalid handles).
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_run_state_derivation_in_namespace(
    engine_ptr: i64,
    viewport_ptr: i64,
    ns_ptr: *const u8,
    ns_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let (Some(engine), Some(vp)) =
            (clone_arc::<AotEngine>(engine_ptr), clone_arc::<AetherHostState>(viewport_ptr))
        else {
            return -1;
        };
        let ns = str_from_raw(ns_ptr, ns_len).to_owned();
        let proto_bytes = engine.run_state_derivation_and_flush_in_namespace(vp, ns);
        if proto_bytes.is_empty() {
            LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
            return 0;
        }
        let Some(cursor) =
            aether_proto_to_cursor(ProtoCursorKind::ScriptExecutionResponse, proto_bytes)
        else {
            return -1;
        };
        let len = move_or_park_bytes(cursor, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Runs sandboxed JavaScript (`evaluate_script_sandboxed_in_row_scope`),
/// encoding the resulting `ScriptExecutionResponse` into UPB cursor bytes.
/// `allowed_rpc` is NUL-delimited UTF-8. `scope` is the dispatching action's
/// serialized `Action.row_scope` (empty binds nothing). Returns `-1` on error,
/// or `>= 0` cursor byte length.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_evaluate_script_sandboxed(
    engine_ptr: i64,
    script_ptr: *const u8,
    script_len: usize,
    ns_ptr: *const u8,
    ns_len: usize,
    is_trusted: u8,
    rpc_nul_ptr: *const u8,
    rpc_nul_len: usize,
    scope_ptr: *const u8,
    scope_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return -1;
        };
        let script = str_from_raw(script_ptr, script_len).to_owned();
        let scope = slice_from_raw(scope_ptr, scope_len).to_vec();
        let ns = str_from_raw(ns_ptr, ns_len).to_owned();
        let allowed: Vec<String> = str_from_raw(rpc_nul_ptr, rpc_nul_len)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let proto_bytes = engine.evaluate_script_sandboxed_in_row_scope(
            script,
            ns,
            is_trusted != 0,
            allowed,
            scope,
        );
        let Some(cursor) =
            aether_proto_to_cursor(ProtoCursorKind::ScriptExecutionResponse, proto_bytes)
        else {
            return -1;
        };
        let len = move_or_park_bytes(cursor, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Evaluates a JS module/bundle at top level (`wrap = false`,
/// `AotEngine::evaluate_script_module`) so top-level `function` declarations
/// register on the realm global object, encoding the resulting
/// `ScriptExecutionResponse` into UPB cursor bytes. Returns `-1` on error, or
/// `>= 0` cursor byte length.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_load_js_bundle(
    engine_ptr: i64,
    script_ptr: *const u8,
    script_len: usize,
    ns_ptr: *const u8,
    ns_len: usize,
    is_trusted: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return -1;
        };
        let script = str_from_raw(script_ptr, script_len).to_owned();
        let ns = str_from_raw(ns_ptr, ns_len).to_owned();
        let proto_bytes = engine.evaluate_script_module(script, ns, is_trusted != 0);
        let Some(cursor) =
            aether_proto_to_cursor(ProtoCursorKind::ScriptExecutionResponse, proto_bytes)
        else {
            return -1;
        };
        let len = move_or_park_bytes(cursor, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Delivers a JSON-RPC 2.0 reply (`reply_ptr..reply_len`) back to the pending `Aether.mcpApp.*`
/// Promise (`cb_ptr..cb_len`) inside `engine_ptr` (`AotEngine::mcp_app_resolve_guest_reply`),
/// writing UPB cursor bytes of `ScriptExecutionResponse` (`0` when empty, `-1` on invalid engine).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_aot_mcp_app_resolve_guest_reply(
    engine_ptr: i64,
    cb_ptr: *const u8,
    cb_len: usize,
    reply_ptr: *const u8,
    reply_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return -1;
        };
        let cb = str_from_raw(cb_ptr, cb_len).to_owned();
        let reply = str_from_raw(reply_ptr, reply_len).to_owned();
        let proto_bytes = engine.mcp_app_resolve_guest_reply(cb, reply);
        if proto_bytes.is_empty() {
            LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
            return 0;
        }
        let Some(cursor) =
            aether_proto_to_cursor(ProtoCursorKind::ScriptExecutionResponse, proto_bytes)
        else {
            return -1;
        };
        let len = move_or_park_bytes(cursor, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Resolves an asynchronous native plugin callback encoded in the
/// `cursor_codec::encode_plugin_result_from_cursor` layout inside `engine_ptr`
/// (`AotEngine::resolve_plugin_result_and_flush`), writing UPB cursor bytes of
/// `ScriptExecutionResponse` for any chained plugin calls (`0` when empty, `-1`
/// on invalid engine or malformed cursor).
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_resolve_plugin_result_cursor(
    engine_ptr: i64,
    cursor_ptr: *const u8,
    cursor_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return -1;
        };
        let cursor_in = slice_from_raw(cursor_ptr, cursor_len);
        let Some(result_proto) = cc::encode_plugin_result_from_cursor(cursor_in) else {
            return -1;
        };
        let proto_bytes = engine.resolve_plugin_result_and_flush(result_proto);
        if proto_bytes.is_empty() {
            LAST_C_BRIDGE_BYTES.with(|slot| slot.borrow_mut().clear());
            return 0;
        }
        let Some(cursor_out) =
            aether_proto_to_cursor(ProtoCursorKind::ScriptExecutionResponse, proto_bytes)
        else {
            return -1;
        };
        let len = move_or_park_bytes(cursor_out, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Invokes `Aether.mcpApp.onTeardown` callbacks in the guest Boa realm, marks `mcp.active = false`,
/// and retires the isolated realm (`AotEngine::mcp_app_invoke_guest_teardown`).
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_mcp_app_invoke_guest_teardown(engine_ptr: i64) {
    catch_ffi((), || {
        if let Some(engine) = clone_arc::<AotEngine>(engine_ptr) {
            engine.mcp_app_invoke_guest_teardown();
        }
    });
}

/// Returns a `+1` retained handle to `engine_ptr`'s `Router`. Release with
/// [`c_aether_router_free`].
#[no_mangle]
pub unsafe extern "C" fn c_aether_aot_get_router(engine_ptr: i64) -> i64 {
    catch_ffi(0, || {
        let Some(engine) = clone_arc::<AotEngine>(engine_ptr) else {
            return 0;
        };
        Arc::into_raw(engine.get_router()) as i64
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_retain(router_ptr: i64) -> i64 {
    catch_ffi(0, || retain_arc::<Router>(router_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_free(router_ptr: i64) {
    catch_ffi((), || release_arc::<Router>(router_ptr));
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_register_route(
    router_ptr: i64,
    path_ptr: *const u8,
    path_len: usize,
    bytes_ptr: *const u8,
    bytes_len: usize,
) {
    catch_ffi((), || {
        let Some(router) = clone_arc::<Router>(router_ptr) else {
            return;
        };
        router.register_route(
            str_from_raw(path_ptr, path_len).to_owned(),
            slice_from_raw(bytes_ptr, bytes_len).to_vec(),
        );
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_seed_root(
    router_ptr: i64,
    path_ptr: *const u8,
    path_len: usize,
) {
    catch_ffi((), || {
        if let Some(router) = clone_arc::<Router>(router_ptr) {
            router.seed_root(str_from_raw(path_ptr, path_len).to_owned());
        }
    });
}

fn parse_nul_route_params(raw: &str) -> Vec<RouteParam> {
    let mut out = Vec::new();
    let mut parts = raw.split('\0');
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        if !k.is_empty() {
            out.push(RouteParam { key: k.to_owned(), value: v.to_owned() });
        }
    }
    out
}

/// Pushes (`replace == 0`) or replaces (`replace != 0`) `path` with NUL-paired
/// `key\0value\0...` parameters and `ScreenTransition` number `transition`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_router_navigate(
    router_ptr: i64,
    path_ptr: *const u8,
    path_len: usize,
    params_nul_ptr: *const u8,
    params_nul_len: usize,
    transition: i32,
    replace: u8,
) -> u8 {
    catch_ffi(0, || {
        let Some(router) = clone_arc::<Router>(router_ptr) else {
            return 0;
        };
        let path = str_from_raw(path_ptr, path_len).to_owned();
        let params = parse_nul_route_params(str_from_raw(params_nul_ptr, params_nul_len));
        let res = if replace != 0 {
            router.replace(path, params, transition)
        } else {
            router.push(path, params, transition)
        };
        u8::from(res.is_ok())
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_pop(router_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(router) = clone_arc::<Router>(router_ptr) else {
            return 0;
        };
        u8::from(router.pop().is_ok())
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_router_reload(router_ptr: i64) -> u8 {
    catch_ffi(0, || {
        let Some(router) = clone_arc::<Router>(router_ptr) else {
            return 0;
        };
        u8::from(router.reload().is_ok())
    })
}

/// Drains queued `ShellNavigationCommand` items from `router_ptr` as cursor
/// bytes: `i32 count`, then per command `(str kind, str path, bytes layout, i32 transition)`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_router_poll_commands(
    router_ptr: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let Some(router) = clone_arc::<Router>(router_ptr) else {
            return 0;
        };
        let commands = router.poll_navigation_commands();
        if commands.is_empty() {
            return 0;
        }
        let mut buf = Vec::new();
        cc::write_i32(&mut buf, i32::try_from(commands.len()).unwrap_or(0));
        for cmd in commands {
            match cmd {
                ShellNavigationCommand::PushScreen { path, layout_bytes, transition } => {
                    cc::write_str(&mut buf, b"PushScreen");
                    cc::write_str(&mut buf, path.as_bytes());
                    cc::write_bytes(&mut buf, &layout_bytes);
                    cc::write_i32(&mut buf, transition);
                }
                ShellNavigationCommand::ReplaceScreen { path, layout_bytes, transition } => {
                    cc::write_str(&mut buf, b"ReplaceScreen");
                    cc::write_str(&mut buf, path.as_bytes());
                    cc::write_bytes(&mut buf, &layout_bytes);
                    cc::write_i32(&mut buf, transition);
                }
                ShellNavigationCommand::PopScreen { path } => {
                    cc::write_str(&mut buf, b"PopScreen");
                    cc::write_str(&mut buf, path.as_bytes());
                    cc::write_bytes(&mut buf, &[]);
                    cc::write_i32(&mut buf, 0);
                }
                ShellNavigationCommand::ReloadScreen { path } => {
                    cc::write_str(&mut buf, b"ReloadScreen");
                    cc::write_str(&mut buf, path.as_bytes());
                    cc::write_bytes(&mut buf, &[]);
                    cc::write_i32(&mut buf, 0);
                }
                ShellNavigationCommand::RefreshViewport => {
                    cc::write_str(&mut buf, b"RefreshViewport");
                    cc::write_str(&mut buf, b"");
                    cc::write_bytes(&mut buf, &[]);
                    cc::write_i32(&mut buf, 0);
                }
            }
        }
        move_or_park_bytes(buf, out_buf, buf_cap)
    })
}

// =============================================================================
// Native Assets, Tokens, Proto-to-Cursor & Formatting Helpers
// =============================================================================

/// Sets the active platform identifier reported in `X-Aether-Platform` and used
/// by `native_assets_to_fetch` when no `NativeAssetSeed` has set one.
#[no_mangle]
pub unsafe extern "C" fn c_aether_set_native_platform(
    platform_ptr: *const u8,
    platform_len: usize,
) {
    catch_ffi((), || {
        let platform = str_from_raw(platform_ptr, platform_len).to_owned();
        if let Ok(mut state) = crate::token_resolver::NATIVE_ASSETS.write() {
            state.platform = platform;
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_load_native_seed(bytes_ptr: *const u8, bytes_len: usize) -> u8 {
    catch_ffi(0, || {
        u8::from(crate::token_resolver::load_native_seed(
            slice_from_raw(bytes_ptr, bytes_len),
            None,
        ))
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_load_style_table_bytes(
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> u8 {
    catch_ffi(0, || {
        u8::from(crate::token_resolver::aether_load_style_table_bytes(
            slice_from_raw(bytes_ptr, bytes_len).to_vec(),
        ))
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_load_tokens_bytes(bytes_ptr: *const u8, bytes_len: usize) -> u8 {
    catch_ffi(0, || {
        u8::from(crate::token_resolver::aether_load_tokens_bytes(
            slice_from_raw(bytes_ptr, bytes_len).to_vec(),
        ))
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_ingest_fetched_native_asset(
    scope: u64,
    kind_ptr: *const u8,
    kind_len: usize,
    hash_ptr: *const u8,
    hash_len: usize,
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> u8 {
    catch_ffi(0, || {
        let kind = str_from_raw(kind_ptr, kind_len).to_owned();
        let hash = str_from_raw(hash_ptr, hash_len).to_owned();
        let bytes = slice_from_raw(bytes_ptr, bytes_len).to_vec();
        u8::from(crate::token_resolver::aether_ingest_fetched_native_asset_in_scope(
            scope, kind, hash, bytes,
        ))
    })
}

/// Writes `aether_native_asset_headers()` as cursor bytes: `i32 count` +
/// `count` `(str key, str value)` pairs, sorted by key for determinism.
#[no_mangle]
pub unsafe extern "C" fn c_aether_native_asset_headers(out_buf: *mut u8, buf_cap: usize) -> usize {
    catch_ffi(0, || {
        let map = crate::token_resolver::aether_native_asset_headers();
        let mut pairs: Vec<(String, String)> = map.into_iter().collect();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut buf = Vec::new();
        cc::write_i32(&mut buf, i32::try_from(pairs.len()).unwrap_or(0));
        for (k, v) in &pairs {
            cc::write_str(&mut buf, k.as_bytes());
            cc::write_str(&mut buf, v.as_bytes());
        }
        move_or_park_bytes(buf, out_buf, buf_cap)
    })
}

/// Writes `aether_native_assets_to_fetch(layout_bytes)` as cursor bytes:
/// `i32 count` + `count` `(str kind, str hash, str path)` triples.
#[no_mangle]
pub unsafe extern "C" fn c_aether_native_assets_to_fetch(
    layout_ptr: *const u8,
    layout_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let fetches = crate::token_resolver::aether_native_assets_to_fetch(
            slice_from_raw(layout_ptr, layout_len).to_vec(),
        );
        if fetches.is_empty() {
            return 0;
        }
        let mut buf = Vec::new();
        cc::write_i32(&mut buf, i32::try_from(fetches.len()).unwrap_or(0));
        for f in &fetches {
            cc::write_str(&mut buf, f.kind.as_bytes());
            cc::write_str(&mut buf, f.hash.as_bytes());
            cc::write_str(&mut buf, f.path.as_bytes());
        }
        move_or_park_bytes(buf, out_buf, buf_cap)
    })
}

/// Writes `aetherux_client_route_url(route, base_path)` (the URL path of
/// `route`'s `.pb` page under `base_path`) as raw UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn c_aether_route_url(
    route_ptr: *const u8,
    route_len: usize,
    base_ptr: *const u8,
    base_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let url = crate::aetherux_client_route_url(
            str_from_raw(route_ptr, route_len).to_owned(),
            str_from_raw(base_ptr, base_len).to_owned(),
        );
        move_or_park_bytes(url.into_bytes(), out_buf, buf_cap)
    })
}

/// Writes `aetherux_client_layout_base_path(layout_bytes)` (a
/// `LayoutResponse`'s normalized `base_path`, empty without one) as raw UTF-8
/// bytes.
#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_base_path(
    layout_ptr: *const u8,
    layout_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let base_path = crate::aetherux_client_layout_base_path(
            slice_from_raw(layout_ptr, layout_len).to_vec(),
        );
        move_or_park_bytes(base_path.into_bytes(), out_buf, buf_cap)
    })
}

#[no_mangle]
pub extern "C" fn c_aether_token_generation() -> u64 {
    catch_ffi(0, token_generation)
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_resolve_color_for_theme(
    key_ptr: *const u8,
    key_len: usize,
    dark: u8,
    high_contrast: u8,
) -> i64 {
    catch_ffi(-1, || {
        crate::token_resolver::aether_resolve_color_for_theme(
            str_from_raw(key_ptr, key_len).to_owned(),
            dark != 0,
            high_contrast != 0,
        )
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_resolve_dimension_dp(key_ptr: *const u8, key_len: usize) -> f64 {
    catch_ffi(-1.0, || {
        crate::token_resolver::aether_resolve_dimension_token_key(
            str_from_raw(key_ptr, key_len).to_owned(),
        )
    })
}

/// Resolves a `surfaceMaterial` design token key to its `SurfaceMaterial` enum value
/// (`aether_resolve_material_token_key`); `0` (unspecified) when undefined.
#[no_mangle]
pub unsafe extern "C" fn c_aether_resolve_material_token_key(
    key_ptr: *const u8,
    key_len: usize,
) -> i32 {
    catch_ffi(0, || {
        crate::token_resolver::aether_resolve_material_token_key(
            str_from_raw(key_ptr, key_len).to_owned(),
        )
    })
}

/// Writes a string design token's UTF-8 value (`aether_resolve_string_token_key`, e.g. a font
/// family) using the one-call byte convention; returns its byte length (`0` when undefined).
#[no_mangle]
pub unsafe extern "C" fn c_aether_resolve_string_token_key(
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let value = crate::token_resolver::aether_resolve_string_token_key(
            str_from_raw(key_ptr, key_len).to_owned(),
        );
        copy_or_park_bytes(value.as_bytes(), out_buf, buf_cap)
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_resolve_material_icon(
    name_ptr: *const u8,
    name_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let resolved = crate::token_resolver::aether_resolve_material_icon(
            str_from_raw(name_ptr, name_len).to_owned(),
        );
        move_or_park_bytes(resolved.into_bytes(), out_buf, buf_cap)
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_icon_flags(name_ptr: *const u8, name_len: usize) -> i32 {
    catch_ffi(0, || {
        crate::token_resolver::aether_icon_flags(str_from_raw(name_ptr, name_len).to_owned())
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_load_icon_bundle_bytes(
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> u8 {
    catch_ffi(0, || {
        if bytes_ptr.is_null() || bytes_len == 0 {
            return 0;
        }
        let slice = std::slice::from_raw_parts(bytes_ptr, bytes_len);
        u8::from(crate::token_resolver::aether_load_icon_bundle_bytes(slice.to_vec()))
    })
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_clear_icon_bundle() {
    let _ = std::panic::catch_unwind(|| {
        crate::token_resolver::aether_clear_icon_bundle();
    });
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_icon_bundle_generation() -> u64 {
    catch_ffi(0, crate::token_resolver::aether_icon_bundle_generation)
}

#[no_mangle]
pub unsafe extern "C" fn c_aether_icon_glyph(
    name_ptr: *const u8,
    name_len: usize,
    fill: i32,
    weight: i32,
    platform: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let name = str_from_raw(name_ptr, name_len).to_owned();
        let bytes = crate::token_resolver::aether_icon_glyph(name, fill, weight, platform);
        move_or_park_bytes(bytes, out_buf, buf_cap)
    })
}

/// Converts a serialized protobuf message (`kind`: 0=Command, 1=Action,
/// 2=Expr, 3=LiteralValue, 4=PluginCall, 5=ScriptExecutionResponse,
/// 6=SvgScene) into compact `cursor_codec` bytes so clients need no protobuf
/// runtime. Returns `-1` on parse error, or `>= 0` cursor byte length.
#[no_mangle]
pub unsafe extern "C" fn c_aether_proto_to_cursor(
    kind: i32,
    bytes_ptr: *const u8,
    bytes_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let cursor_kind = match kind {
            0 => ProtoCursorKind::Command,
            1 => ProtoCursorKind::Action,
            2 => ProtoCursorKind::Expr,
            3 => ProtoCursorKind::LiteralValue,
            4 => ProtoCursorKind::PluginCall,
            5 => ProtoCursorKind::ScriptExecutionResponse,
            6 => ProtoCursorKind::SvgScene,
            _ => return -1,
        };
        let bytes = slice_from_raw(bytes_ptr, bytes_len).to_vec();
        let Some(cursor) = aether_proto_to_cursor(cursor_kind, bytes) else {
            return -1;
        };
        let len = move_or_park_bytes(cursor, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Extracts `ExprReads` for a serialized CEL `Expr` AST as cursor bytes:
/// `nullable_str state_key`, `nullable_str string_constant`, `vec_str idents`,
/// `vec_str select_roots`, `vec_str select_paths`, `vec_str calls`.
/// Returns `-1` when `ast` is not a valid `Expr`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_expr_reads(
    ast_ptr: *const u8,
    ast_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let Some(reads) = aether_expr_reads(slice_from_raw(ast_ptr, ast_len).to_vec()) else {
            return -1;
        };
        let mut buf = Vec::new();
        cc::write_nullable_str(
            &mut buf,
            reads.state_key.is_some(),
            reads.state_key.as_deref().unwrap_or("").as_bytes(),
        );
        cc::write_nullable_str(
            &mut buf,
            reads.string_constant.is_some(),
            reads.string_constant.as_deref().unwrap_or("").as_bytes(),
        );
        for list in [&reads.idents, &reads.select_roots, &reads.select_paths, &reads.calls] {
            cc::write_i32(&mut buf, i32::try_from(list.len()).unwrap_or(0));
            for item in list {
                cc::write_str(&mut buf, item.as_bytes());
            }
        }
        let len = move_or_park_bytes(buf, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Writes the evaluated args of an `INVOKE_HOST_FUNCTION` command (NUL-paired
/// `key\0value\0...`, values as the client evaluated them) into its typed
/// `payload` of message type `payload_type`
/// ([`crate::proto_wire::patch_host_payload`]), so a host handler receives
/// the final message. Returns the patched payload's length, or `-1` when the
/// type has no registered schema, no arg names one of its fields, or an arg
/// does not fit its field: the caller then passes the payload as authored.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_patch_host_payload(
    type_ptr: *const u8,
    type_len: usize,
    payload_ptr: *const u8,
    payload_len: usize,
    args_nul_ptr: *const u8,
    args_nul_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let payload_type = str_from_raw(type_ptr, type_len);
        let payload = slice_from_raw(payload_ptr, payload_len);
        let args = crate::nul_pairs(str_from_raw(args_nul_ptr, args_nul_len));
        let Some(patched) = crate::proto_wire::patch_host_payload(payload_type, payload, &args)
        else {
            return -1;
        };
        let len = move_or_park_bytes(patched, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

/// Registers a serialized `ProtoSchemaTable` (`crate::proto_schema`): message
/// schemas for wire-backed entities and typed host-command payloads that ship
/// outside a screen. Returns `1` when the bytes parsed, else `0`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_load_proto_schema_table_bytes(
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> u8 {
    catch_ffi(0, || {
        u8::from(crate::proto_schema::load_table_bytes(slice_from_raw(bytes_ptr, bytes_len)))
    })
}

/// Formats an IEEE-754 number using ECMAScript `Number::toString` rules
/// (`ast_evaluator::js_number_to_string`) for slider/numeric control parity.
#[no_mangle]
pub unsafe extern "C" fn c_aether_js_number_to_string(
    value: f64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    catch_ffi(0, || {
        let s = crate::ast_evaluator::js_number_to_string(value);
        move_or_park_bytes(s.into_bytes(), out_buf, buf_cap)
    })
}

/// Prepares a `SERVER_ACTION` request body (`content_type`, `accept`, `body`)
/// from NUL-paired `key\0value\0...` parameters, returning cursor bytes:
/// `str content_type`, `str accept`, `bytes body`, or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_prepare_server_action_request(
    transport: i32,
    enc_type: i32,
    action_ptr: *const u8,
    action_len: usize,
    rollback_ptr: *const u8,
    rollback_len: usize,
    params_nul_ptr: *const u8,
    params_nul_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_ffi(-1, || {
        let action = str_from_raw(action_ptr, action_len).to_owned();
        let rollback = str_from_raw(rollback_ptr, rollback_len).to_owned();
        let mut params = Vec::new();
        let mut parts = str_from_raw(params_nul_ptr, params_nul_len).split('\0');
        while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            if !k.is_empty() {
                params.push(crate::StateChange { key: k.to_owned(), value: v.to_owned() });
            }
        }
        let Ok(req) = crate::aether_prepare_server_action_request_with_encoding(
            transport, enc_type, action, rollback, params,
        ) else {
            return -1;
        };
        let mut buf = Vec::with_capacity(req.body.len() + 64);
        cc::write_str(&mut buf, req.content_type.as_bytes());
        cc::write_str(&mut buf, req.accept.as_bytes());
        cc::write_bytes(&mut buf, &req.body);
        let len = move_or_park_bytes(buf, out_buf, buf_cap);
        isize::try_from(len).unwrap_or(isize::MAX)
    })
}

// =============================================================================
// CSS Flexbox / Overlay Layout Solver C-ABI (`layout_ffi.rs`)
// =============================================================================

/// `#[repr(C)]` mirror of [`aether_layout_solver::WireInput`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CLayoutWireInput {
    pub run_mode: i32,
    pub known_w: f32,
    pub known_h: f32,
    pub avail_w_kind: i32,
    pub avail_w: f32,
    pub avail_h_kind: i32,
    pub avail_h: f32,
    pub parent_w: f32,
    pub parent_h: f32,
    pub min_w: f32,
    pub min_h: f32,
    pub sizing_mode: i32,
}

impl From<CLayoutWireInput> for WireInput {
    fn from(c: CLayoutWireInput) -> Self {
        Self {
            run_mode: c.run_mode,
            known_w: c.known_w,
            known_h: c.known_h,
            avail_w_kind: c.avail_w_kind,
            avail_w: c.avail_w,
            avail_h_kind: c.avail_h_kind,
            avail_h: c.avail_h,
            parent_w: c.parent_w,
            parent_h: c.parent_h,
            min_w: c.min_w,
            min_h: c.min_h,
            sizing_mode: c.sizing_mode,
        }
    }
}

impl From<&WireInput> for CLayoutWireInput {
    fn from(w: &WireInput) -> Self {
        Self {
            run_mode: w.run_mode,
            known_w: w.known_w,
            known_h: w.known_h,
            avail_w_kind: w.avail_w_kind,
            avail_w: w.avail_w,
            avail_h_kind: w.avail_h_kind,
            avail_h: w.avail_h,
            parent_w: w.parent_w,
            parent_h: w.parent_h,
            min_w: w.min_w,
            min_h: w.min_h,
            sizing_mode: w.sizing_mode,
        }
    }
}

/// Host child measurement callback for [`c_aether_layout_solve`]. Returns `0`
/// on success (writing border-box dp size to `*out_w` and `*out_h`), or
/// non-zero to abort the solve with `ERR_HOST_FAILURE`.
pub type CLayoutMeasureCallback = unsafe extern "C" fn(
    ctx: *mut c_void,
    child_index: i32,
    input: *const CLayoutWireInput,
    out_w: *mut f32,
    out_h: *mut f32,
) -> i32;

/// Optional host child first-baseline callback for [`c_aether_layout_solve`].
/// Writes a finite baseline, `±inf` when the child has no baseline, or `NaN`
/// when unknown; returns `0` on success or non-zero on failure.
pub type CLayoutBaselineCallback = unsafe extern "C" fn(
    ctx: *mut c_void,
    child_index: i32,
    width: f32,
    height: f32,
    out_baseline: *mut f32,
) -> i32;

struct CMeasureBridge {
    ctx: *mut c_void,
    measure_cb: Option<CLayoutMeasureCallback>,
    baseline_cb: Option<CLayoutBaselineCallback>,
}

impl MeasureBridge for CMeasureBridge {
    fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure> {
        let Some(cb) = self.measure_cb else {
            return Ok(Size::ZERO);
        };
        let Ok(idx) = i32::try_from(child) else {
            return Err(HostFailure);
        };
        let c_in = CLayoutWireInput::from(input);
        let mut w = 0.0f32;
        let mut h = 0.0f32;
        let rc = unsafe { cb(self.ctx, idx, &c_in, &mut w, &mut h) };
        if rc != 0 {
            Err(HostFailure)
        } else {
            Ok(Size::new(w, h))
        }
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Result<Option<f32>, HostFailure> {
        let Some(cb) = self.baseline_cb else {
            return Ok(None);
        };
        let Ok(idx) = i32::try_from(child) else {
            return Err(HostFailure);
        };
        let mut baseline = f32::INFINITY;
        let rc = unsafe { cb(self.ctx, idx, size.width, size.height, &mut baseline) };
        if rc != 0 {
            return Err(HostFailure);
        }
        if baseline.is_infinite() {
            Ok(None)
        } else {
            Ok(Some(baseline))
        }
    }
}

/// Lists solver children of `handle` in record order as `[handle, flags]`
/// `i64` pairs (`2 * count` slots). Returns `count` (writing pairs only when
/// `out_cap_i64s >= 2 * count`) or a negative `ERR_*` code.
#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_children(
    viewport_ptr: i64,
    handle: i64,
    out_pairs: *mut i64,
    out_cap_i64s: usize,
) -> i32 {
    catch_ffi(aether_layout_solver::record::ERR_STALE_HANDLE, || {
        if viewport_ptr == 0 {
            return aether_layout_solver::record::ERR_STALE_HANDLE;
        }
        let vp = &*(viewport_ptr as *const AetherHostState);
        let guard = vp.render_tree.load();
        let Some(tree) = guard.as_ref() else {
            return aether_layout_solver::record::ERR_STALE_HANDLE;
        };
        let env = LayoutEnv::from_viewport(vp);
        let mut empty: [i64; 0] = [];
        let out_slice = if out_pairs.is_null() || out_cap_i64s == 0 {
            &mut empty[..]
        } else {
            std::slice::from_raw_parts_mut(out_pairs, out_cap_i64s)
        };
        layout_children(tree, &env, &GlobalTokens, handle, out_slice)
    })
}

/// Writes `[left, top, right, bottom]` padding+border insets in dp for
/// container `handle` (`cb_width`: NaN for `None`). Returns `4` or negative
/// `ERR_*`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_insets(
    viewport_ptr: i64,
    handle: i64,
    cb_width: f32,
    out_4_f32s: *mut f32,
) -> i32 {
    catch_ffi(aether_layout_solver::record::ERR_STALE_HANDLE, || {
        if viewport_ptr == 0 || out_4_f32s.is_null() {
            return aether_layout_solver::record::ERR_INVALID_INPUT;
        }
        let vp = &*(viewport_ptr as *const AetherHostState);
        let guard = vp.render_tree.load();
        let Some(tree) = guard.as_ref() else {
            return aether_layout_solver::record::ERR_STALE_HANDLE;
        };
        let env = LayoutEnv::from_viewport(vp);
        let cb = if cb_width.is_finite() && cb_width >= 0.0 { Some(cb_width) } else { None };
        let out_slice = std::slice::from_raw_parts_mut(out_4_f32s, 4);
        layout_insets(tree, &env, &GlobalTokens, handle, cb, out_slice)
    })
}

/// Invalidates cached solves for `handle` and its ancestors when a host-sized
/// leaf (such as an `IMAGE` or `INPUT`) changes intrinsic size without a tree
/// edit.
#[no_mangle]
pub unsafe extern "C" fn c_aether_layout_mark_dirty(viewport_ptr: i64, handle: i64) {
    catch_ffi((), || {
        if viewport_ptr == 0 {
            return;
        }
        let vp = &*(viewport_ptr as *const AetherHostState);
        let guard = vp.render_tree.load();
        if let Some(tree) = guard.as_ref() {
            vp.flex_solve_cache.mark_dirty(tree, handle);
        }
    });
}

/// Solves CSS Flexbox / Overlay layout for container `handle` via
/// [`layout_solve_cached`], writing the 7-float header plus `5 * count` child
/// frame floats into `(out_floats, out_len)`. Returns records written (`>= 0`)
/// or negative `ERR_*`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_layout_solve(
    viewport_ptr: i64,
    handle: i64,
    input: *const CLayoutWireInput,
    ctx: *mut c_void,
    measure_cb: Option<CLayoutMeasureCallback>,
    baseline_cb: Option<CLayoutBaselineCallback>,
    out_floats: *mut f32,
    out_len: usize,
) -> i32 {
    catch_ffi(aether_layout_solver::record::ERR_INVALID_INPUT, || {
        if viewport_ptr == 0 || input.is_null() || out_floats.is_null() {
            return aether_layout_solver::record::ERR_INVALID_INPUT;
        }
        let vp = &*(viewport_ptr as *const AetherHostState);
        let guard = vp.render_tree.load();
        let Some(tree) = guard.as_ref() else {
            return aether_layout_solver::record::ERR_STALE_HANDLE;
        };
        let env = LayoutEnv::from_viewport(vp);
        let wire_in = WireInput::from(*input);
        let mut bridge = CMeasureBridge { ctx, measure_cb, baseline_cb };
        let out_slice = std::slice::from_raw_parts_mut(out_floats, out_len);
        layout_solve_cached(
            &vp.flex_solve_cache,
            tree,
            &env,
            &GlobalTokens,
            token_generation(),
            handle,
            &wire_in,
            &mut bridge,
            out_slice,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protobuf::Serialize as _;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn layout_stream_frame_header_reads_the_varint_length() {
        unsafe {
            // 300 = 0xac 0x02: a two-byte header, whatever of the payload has arrived.
            let header = [0xac, 0x02, 0x00];
            assert_eq!(c_aether_layout_stream_frame_header(header.as_ptr(), 3), (2 << 32) | 300);
            assert_eq!(c_aether_layout_stream_frame_header(header.as_ptr(), 1), -1);
            assert_eq!(c_aether_layout_stream_frame_header(std::ptr::null(), 0), -1);
            let too_long = [0xff; 12];
            assert_eq!(c_aether_layout_stream_frame_header(too_long.as_ptr(), 12), -2);
        }
    }

    #[test]
    fn state_store_lifecycle_and_change_listener_round_trip() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_change(
            _ctx: *mut c_void,
            key_ptr: *const u8,
            key_len: usize,
            val_ptr: *const u8,
            val_len: usize,
        ) {
            let k = std::str::from_utf8(std::slice::from_raw_parts(key_ptr, key_len)).unwrap();
            let v = std::str::from_utf8(std::slice::from_raw_parts(val_ptr, val_len)).unwrap();
            if k == "counter" && v == "42" {
                CALLS.fetch_add(1, Ordering::SeqCst);
            }
        }
        unsafe extern "C" fn on_drop(_ctx: *mut c_void) {
            DROPS.fetch_add(1, Ordering::SeqCst);
        }

        CALLS.store(0, Ordering::SeqCst);
        DROPS.store(0, Ordering::SeqCst);

        unsafe {
            let store = c_aether_state_store_new();
            assert_ne!(store, 0);
            let token = c_aether_state_store_add_listener(
                store,
                std::ptr::null_mut(),
                Some(on_change),
                Some(on_drop),
            );
            assert_ne!(token, 0);

            c_aether_state_store_set(store, b"counter".as_ptr(), 7, b"42".as_ptr(), 2);
            assert_eq!(CALLS.load(Ordering::SeqCst), 1);

            let mut buf = [0u8; 16];
            let n = c_aether_state_store_get(store, b"counter".as_ptr(), 7, buf.as_mut_ptr(), 16);
            assert_eq!(n, 2);
            assert_eq!(&buf[..2], b"42");

            // Overflow path parks into thread-local buffer without losing bytes.
            let big = "x".repeat(128);
            c_aether_state_store_set(store, b"big".as_ptr(), 3, big.as_ptr(), big.len());
            let needed = c_aether_state_store_get(store, b"big".as_ptr(), 3, buf.as_mut_ptr(), 16);
            assert_eq!(needed, 128);
            let mut full = vec![0u8; 128];
            let read = c_aether_read_result_bytes(full.as_mut_ptr(), 128);
            assert_eq!(read, 128);
            assert_eq!(full, big.as_bytes());

            c_aether_state_store_remove_listener(store, token);
            assert_eq!(DROPS.load(Ordering::SeqCst), 1);
            c_aether_state_store_free(store);
        }
    }

    #[test]
    fn viewport_and_layout_solver_round_trip() {
        let lock = crate::test_link::lock();
        let mut root = crate::layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(crate::layout_rust_proto::NodeType::Stack);
        root.layout_style_mut().set_direction(crate::layout_rust_proto::StackDirection::Horizontal);
        root.layout_style_mut().width_mut().set_dp(300.0);
        root.layout_style_mut().height_mut().set_dp(100.0);

        let mut child = crate::layout_rust_proto::UINode::new();
        child.set_id("child_a");
        child.set_type(crate::layout_rust_proto::NodeType::Box);
        child.layout_style_mut().set_flex_grow(1.0);
        child.layout_style_mut().height_mut().set_dp(40.0);
        root.children_mut().push(child);

        let mut screen = crate::layout_rust_proto::UIScreen::new();
        screen.set_title("Hello Flutter");
        screen.set_root(root);
        let linked = lock.bytes(&screen.serialize().unwrap());

        unsafe {
            let store = c_aether_state_store_new();
            let vp = c_aether_viewport_new();
            let rc = c_aether_viewport_apply_layout(
                vp,
                store,
                linked.as_ptr(),
                linked.len(),
                std::ptr::null_mut(),
                0,
            );
            assert_eq!(rc, 0);

            let mut title_buf = [0u8; 32];
            let title_len = c_aether_viewport_title(vp, title_buf.as_mut_ptr(), title_buf.len());
            assert_eq!(&title_buf[..title_len], b"Hello Flutter");

            let root_h = crate::c_node_tree::c_upb_tree_root(vp);
            assert!(root_h >= 0);

            let mut pairs = [0i64; 4];
            let child_count = c_aether_layout_children(vp, root_h, pairs.as_mut_ptr(), 4);
            assert_eq!(child_count, 1);

            let input = CLayoutWireInput {
                run_mode: aether_layout_solver::host::RUN_PERFORM_LAYOUT,
                known_w: f32::NAN,
                known_h: f32::NAN,
                avail_w_kind: aether_layout_solver::host::AVAIL_DEFINITE,
                avail_w: 300.0,
                avail_h_kind: aether_layout_solver::host::AVAIL_DEFINITE,
                avail_h: 100.0,
                parent_w: 300.0,
                parent_h: 100.0,
                min_w: 0.0,
                min_h: 0.0,
                sizing_mode: aether_layout_solver::host::SIZING_INHERENT,
            };
            let mut out = [0.0f32; 12];
            let written = c_aether_layout_solve(
                vp,
                root_h,
                &input,
                std::ptr::null_mut(),
                None,
                None,
                out.as_mut_ptr(),
                out.len(),
            );
            assert_eq!(written, 1);
            assert_eq!(out[0], 300.0);
            assert_eq!(out[1], 100.0);
            // Child 0 grew across the 300dp row!
            assert_eq!(out[9], 300.0);
            assert_eq!(out[10], 40.0);

            c_aether_viewport_free(vp);
            c_aether_state_store_free(store);
        }
    }

    #[test]
    fn flutter_uses_the_design_tokens_of_the_os_it_runs_on() {
        let _lock = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        unsafe {
            c_aether_set_native_platform(b"flutter".as_ptr(), 7);
            let mut buf = [0u8; 256];
            let len = c_aether_native_asset_headers(buf.as_mut_ptr(), buf.len());
            assert!(len > 0);
            let headers = crate::token_resolver::aether_native_asset_headers();
            // Flutter renders with the host OS's tokens (Android's on hosts
            // that are neither iOS nor macOS, like this test's).
            let host = if cfg!(target_os = "ios") {
                "ios"
            } else if cfg!(target_os = "macos") {
                "macos"
            } else {
                "android"
            };
            assert_eq!(headers.get("X-Aether-Platform").map(String::as_str), Some(host));

            let mut resp = crate::layout_rust_proto::LayoutResponse::new();
            resp.set_tokens_hash("deadbeef");
            let fetches = crate::token_resolver::native_assets_to_fetch(&resp);
            assert!(
                fetches.iter().any(|f| f.kind == "tokens"
                    && f.path == format!("/_aether/styles/tokens.{host}.deadbeef.pb")),
                "expected tokens.{host}.deadbeef.pb in {fetches:?}"
            );
            // A static page from a sub-path host names its assets under its
            // `base_path`.
            resp.set_base_path("/apps/site");
            let fetches = crate::token_resolver::native_assets_to_fetch(&resp);
            assert!(
                fetches.iter().any(|f| f.kind == "tokens"
                    && f.path == format!("/apps/site/_aether/styles/tokens.{host}.deadbeef.pb")),
                "expected the base path in {fetches:?}"
            );
            c_aether_set_native_platform(std::ptr::null(), 0);
        }
    }

    #[test]
    fn mcp_app_and_agent_tools_c_abi_round_trip() {
        let lock = crate::test_link::lock();
        let mut embed = crate::layout_rust_proto::McpAppEmbed::new();
        embed.set_id("seat_map");
        embed.set_server("flights");
        embed.set_display_mode(crate::layout_rust_proto::McpAppDisplayMode::Pip);
        let mut uri_expr = crate::ProtoExpr::new();
        uri_expr.ident_expr_mut().set_name("uri");
        embed.set_resource_uri_expr(uri_expr);
        let mut in_expr = crate::ProtoExpr::new();
        in_expr.ident_expr_mut().set_name("args");
        embed.set_input_expr(in_expr);
        let mut res_expr = crate::ProtoExpr::new();
        res_expr.ident_expr_mut().set_name("res");
        embed.set_result_expr(res_expr);
        let mut tr_expr = crate::ProtoExpr::new();
        tr_expr.ident_expr_mut().set_name("$event.name");
        embed.set_tool_call_result_expr(tr_expr);
        embed.accepted_formats_mut().push(crate::layout_rust_proto::McpAppFormat::Html);

        for (trigger, key) in
            [("onToolCall", "called"), ("onMessage", "messaged"), ("onError", "failed")]
        {
            let mut action = crate::layout_rust_proto::Action::new();
            action.set_trigger(trigger);
            let mut cmd = crate::layout_rust_proto::Command::new();
            cmd.set_type(crate::layout_rust_proto::CommandType::SetState);
            cmd.set_state_params_mut().set_key(key);
            cmd.set_state_params_mut().value_mut().set_string_value("x");
            action.commands_mut().push(cmd);
            embed.actions_mut().push(action);
        }

        let mut root = crate::layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(crate::layout_rust_proto::NodeType::Box);
        let mut slot = crate::layout_rust_proto::UINode::new();
        slot.set_id("seat_map");
        slot.set_type(crate::layout_rust_proto::NodeType::Html);
        slot.mcp_app_slot_mut().set_embed_id("seat_map");
        slot.mcp_app_slot_mut().set_role(crate::layout_rust_proto::McpAppSlotRole::Sole);
        root.children_mut().push(slot);

        let mut screen = crate::layout_rust_proto::UIScreen::new();
        screen.set_title("MCP C ABI");
        screen.set_root(root);
        screen.mcp_app_embeds_mut().push(embed);
        let mut tool = crate::layout_rust_proto::AgentToolDeclaration::new();
        tool.set_name("search");
        let mut q = crate::layout_rust_proto::AgentToolParam::new();
        q.set_name("q");
        q.set_bound_state_key("q");
        tool.parameters_mut().push(q);
        let mut result = crate::ProtoExpr::new();
        result.ident_expr_mut().set_name("q");
        tool.set_result_expr(result);
        screen.agent_tools_mut().push(tool);
        let linked = lock.bytes(&screen.serialize().unwrap());

        unsafe fn call_bytes(f: impl FnOnce(*mut u8, usize) -> usize) -> Vec<u8> {
            let mut inline = [0u8; 64];
            let len = f(inline.as_mut_ptr(), inline.len());
            if len == 0 {
                return Vec::new();
            }
            if len <= inline.len() {
                return inline[..len].to_vec();
            }
            let mut full = vec![0u8; len];
            let read = c_aether_read_result_bytes(full.as_mut_ptr(), len);
            assert_eq!(read, len);
            full
        }

        unsafe {
            // Null-handle guards.
            assert_eq!(c_aether_viewport_mcp_app_has_embeds(0), 0);
            assert_eq!(c_aether_viewport_mcp_app_embeds(0, std::ptr::null_mut(), 0), 0);
            assert_eq!(c_aether_viewport_agent_tools_has_tools(0), 0);
            assert_eq!(c_aether_viewport_agent_tools_catalog(0, 0, std::ptr::null_mut(), 0), 0);

            let store = c_aether_state_store_new();
            let vp = c_aether_viewport_new();
            assert_eq!(c_aether_viewport_mcp_app_has_embeds(vp), 0);
            let rc = c_aether_viewport_apply_layout(
                vp,
                store,
                linked.as_ptr(),
                linked.len(),
                std::ptr::null_mut(),
                0,
            );
            assert_eq!(rc, 0);
            assert_eq!(c_aether_viewport_mcp_app_has_embeds(vp), 1);

            // Slot state seeded on apply.
            let status_key = b"mcp_apps.seat_map.status";
            let status = call_bytes(|ob, bc| {
                c_aether_state_store_get(store, status_key.as_ptr(), status_key.len(), ob, bc)
                    .max(0) as usize
            });
            assert_eq!(status, b"loading");

            // Embed table cursor: count=1, ("seat_map", "flights", "pip").
            let embeds = call_bytes(|ob, bc| c_aether_viewport_mcp_app_embeds(vp, ob, bc));
            let mut expected_embeds = Vec::new();
            cc::write_i32(&mut expected_embeds, 1);
            cc::write_str(&mut expected_embeds, b"seat_map");
            cc::write_str(&mut expected_embeds, b"flights");
            cc::write_str(&mut expected_embeds, b"pip");
            assert_eq!(embeds, expected_embeds);

            // Dynamic URI evaluation via CEL against StateStore.
            let id = b"seat_map";
            assert!(call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_uri(vp, id.as_ptr(), id.len(), store, ob, bc)
            })
            .is_empty());
            c_aether_state_store_set(store, b"uri".as_ptr(), 3, b"ui://flights/b".as_ptr(), 14);
            let uri = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_uri(vp, id.as_ptr(), id.len(), store, ob, bc)
            });
            assert_eq!(uri, b"ui://flights/b");

            // Resolver URL & validation cursor.
            let base = b"https://app.example/screens/home";
            let raw_uri = b"ui://flights/seat map";
            let srv = b"flights";
            let resolve_url = call_bytes(|ob, bc| {
                c_aether_mcp_app_resolve_request_url(
                    base.as_ptr(),
                    base.len(),
                    raw_uri.as_ptr(),
                    raw_uri.len(),
                    srv.as_ptr(),
                    srv.len(),
                    ob,
                    bc,
                )
            });
            assert_eq!(
                std::str::from_utf8(&resolve_url).unwrap(),
                "https://app.example/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fflights%2Fseat%20map&server=flights&accept=html"
            );
            let ok_body = br#"{"format":"html","url":"/_aether/api/v1/mcp_apps/resource?server=f&uri=x&v=1","meta":{"permissions":["camera","clipboardWrite","bogus"]},"trusted":true}"#;
            let validated = call_bytes(|ob, bc| {
                c_aether_mcp_app_validate_resolution(
                    ok_body.as_ptr(),
                    ok_body.len(),
                    200,
                    base.as_ptr(),
                    base.len(),
                    0,
                    ob,
                    bc,
                )
            });
            assert_eq!(validated[0], 1);
            let untrusted_host = call_bytes(|ob, bc| {
                c_aether_mcp_app_validate_resolution(
                    ok_body.as_ptr(),
                    ok_body.len(),
                    200,
                    base.as_ptr(),
                    base.len(),
                    1,
                    ob,
                    bc,
                )
            });
            assert_eq!(untrusted_host[0], 1);
            assert_ne!(
                validated, untrusted_host,
                "host function resolution strips allow permissions"
            );

            // Lifecycle actions cursor.
            let trig = b"onError";
            let ev = br#"{"error":"boom","kind":"resolve"}"#;
            let actions = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_actions(
                    vp,
                    id.as_ptr(),
                    id.len(),
                    trig.as_ptr(),
                    trig.len(),
                    ev.as_ptr(),
                    ev.len(),
                    ob,
                    bc,
                )
            });
            assert_eq!(&actions[..4], &1i32.to_le_bytes());

            // SEP-1865 handshake, tool call completion, notifications, and session reset.
            let init_msg = br#"{"jsonrpc":"2.0","id":1,"method":"ui/initialize","params":{}}"#;
            let init_out = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_handle_message(
                    vp,
                    id.as_ptr(),
                    id.len(),
                    init_msg.as_ptr(),
                    init_msg.len(),
                    b"dark".as_ptr(),
                    4,
                    b"9.9".as_ptr(),
                    3,
                    ob,
                    bc,
                )
            });
            let reply_len = i32::from_le_bytes(init_out[0..4].try_into().unwrap()) as usize;
            let reply_json: serde_json::Value =
                serde_json::from_slice(&init_out[4..4 + reply_len]).unwrap();
            assert_eq!(reply_json["result"]["hostContext"]["theme"], "dark");
            assert_eq!(reply_json["result"]["hostContext"]["displayMode"], "pip");

            let ready_msg = br#"{"jsonrpc":"2.0","method":"ui/notifications/initialized"}"#;
            let ready_out = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_handle_message(
                    vp,
                    id.as_ptr(),
                    id.len(),
                    ready_msg.as_ptr(),
                    ready_msg.len(),
                    b"dark".as_ptr(),
                    4,
                    b"9.9".as_ptr(),
                    3,
                    ob,
                    bc,
                )
            });
            assert_eq!(*ready_out.last().unwrap(), 1, "became_ready flag set");

            let tc_reply = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_complete_tool_call(
                    vp,
                    id.as_ptr(),
                    id.len(),
                    store,
                    b"7".as_ptr(),
                    1,
                    br#"{"name":"book","arguments":{"seat":"4A"}}"#.as_ptr(),
                    41,
                    ob,
                    bc,
                )
            });
            let tc_val: serde_json::Value = serde_json::from_slice(&tc_reply).unwrap();
            assert_eq!(tc_val, serde_json::json!({"jsonrpc": "2.0", "id": 7, "result": "book"}));

            c_aether_state_store_set(
                store,
                b"args".as_ptr(),
                4,
                br#"{"flight":"LX1"}"#.as_ptr(),
                16,
            );
            let notifs = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_pending_notifications(
                    vp,
                    id.as_ptr(),
                    id.len(),
                    store,
                    b"dark".as_ptr(),
                    4,
                    ob,
                    bc,
                )
            });
            assert_eq!(i32::from_le_bytes(notifs[0..4].try_into().unwrap()), 1);

            let teardown = call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_reset_session(vp, id.as_ptr(), id.len(), ob, bc)
            });
            let td_val: serde_json::Value = serde_json::from_slice(&teardown).unwrap();
            assert_eq!(td_val["method"], "ui/resource-teardown");
            assert!(call_bytes(|ob, bc| {
                c_aether_viewport_mcp_app_reset_session(vp, id.as_ptr(), id.len(), ob, bc)
            })
            .is_empty());

            // Agent tools.
            assert_eq!(c_aether_viewport_agent_tools_has_tools(vp), 1);
            let catalog =
                call_bytes(|ob, bc| c_aether_viewport_agent_tools_catalog(vp, store, ob, bc));
            let catalog: serde_json::Value = serde_json::from_slice(&catalog).unwrap();
            assert_eq!(catalog[0]["name"], "search");
            assert_eq!(catalog[0]["available"], true);
            let refused = call_bytes(|ob, bc| {
                c_aether_viewport_agent_tool_prepare_invocation(
                    vp,
                    b"nope".as_ptr(),
                    4,
                    b"{}".as_ptr(),
                    2,
                    store,
                    ob,
                    bc,
                )
            });
            assert_eq!(refused[0], 0, "an unknown tool is refused");
            let args = br#"{"q":"sfo"}"#;
            let prepared = call_bytes(|ob, bc| {
                c_aether_viewport_agent_tool_prepare_invocation(
                    vp,
                    b"search".as_ptr(),
                    6,
                    args.as_ptr(),
                    args.len(),
                    store,
                    ob,
                    bc,
                )
            });
            assert_eq!(prepared[0], 1, "the call is prepared");
            let result = call_bytes(|ob, bc| {
                c_aether_viewport_agent_tool_evaluate_result(
                    vp,
                    b"search".as_ptr(),
                    6,
                    b"{}".as_ptr(),
                    2,
                    store,
                    ob,
                    bc,
                )
            });
            assert_eq!(result, b"sfo", "the bound state key was written");
            let submission = call_bytes(|ob, bc| {
                c_aether_viewport_agent_tool_submission(
                    vp,
                    b"search".as_ptr(),
                    6,
                    b"{}".as_ptr(),
                    2,
                    store,
                    ob,
                    bc,
                )
            });
            assert!(!submission.is_empty());

            c_aether_viewport_free(vp);
            c_aether_state_store_free(store);
        }
    }

    #[test]
    fn c_bridge_append_state_string_and_push_json_batch() {
        unsafe {
            let store = c_aether_state_store_new();
            let k = b"chat";
            c_aether_state_store_append_state_string(store, k.as_ptr(), k.len(), b"hi".as_ptr(), 2);
            c_aether_state_store_append_state_string(store, k.as_ptr(), k.len(), b"".as_ptr(), 0);
            let f1 = br#"{"state_delta":[{"op":"append_text","path":"/chat","value":" "}]}"#;
            let f2 = br#"{"state_delta":[{"op":"append_text","path":"/chat","value":"there"}]}"#;
            let mut framed = Vec::new();
            for f in [f1.as_slice(), f2.as_slice()] {
                framed.extend_from_slice(&(f.len() as u32).to_le_bytes());
                framed.extend_from_slice(f);
            }
            assert_eq!(
                c_aether_state_store_apply_push_json_batch(store, framed.as_ptr(), framed.len(), 1),
                1
            );
            // Truncated frame header and null pointer with non-zero length fail closed with 0.
            assert_eq!(
                c_aether_state_store_apply_push_json_batch(store, [1u8, 2].as_ptr(), 2, 1),
                0
            );
            assert_eq!(
                c_aether_state_store_apply_push_json_batch(store, std::ptr::null(), 4, 1),
                0
            );
            let mut buf = [0u8; 32];
            let n =
                c_aether_state_store_get(store, k.as_ptr(), k.len(), buf.as_mut_ptr(), buf.len());
            assert_eq!(n, 8);
            assert_eq!(&buf[..8], b"hi there");
            c_aether_state_store_free(store);
        }
    }

    #[test]
    fn c_bridge_declares_no_panic_sites() {
        let src = include_str!("c_bridge.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        for needle in [".unwrap()", ".expect(", "panic!(", "unreachable!(", "todo!("] {
            assert!(
                !prod.contains(needle),
                "core/src/c_bridge.rs production code must be panic-free; found `{needle}`"
            );
        }
    }
}
