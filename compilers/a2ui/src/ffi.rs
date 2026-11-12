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

//! C ABI for the A2UI v1.0 compiler, streaming [`Session`], and action
//! envelope decoder.
//!
//! Mirrors the error-reporting and memory-ownership contract of
//! `compilers/jsx/src/ffi.rs`:
//!
//! * **Failure:** Every entry point catches panics across the FFI boundary (`catch_unwind`) and
//!   records diagnostics or failure messages in a thread-local slot read via
//!   [`aether_a2ui_last_report`].
//! * **Ownership:** Byte buffers returned by [`aether_a2ui_compile`],
//!   [`aether_a2ui_session_screen`], and [`aether_a2ui_session_patches`] are freed with
//!   [`aether_a2ui_free_buffer`]. C strings returned by [`aether_a2ui_action_message`] (including
//!   `*out_route`) and [`aether_a2ui_last_report`] are freed with [`aether_a2ui_free_string`].
//!   Session handles from [`aether_a2ui_session_new`] are freed with [`aether_a2ui_session_free`].

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};

use aether_common::DiagnosticSink;
use protobuf::Serialize as _;

use crate::action::{action_message, normalize_route};
use crate::session::Session;
use crate::{compile, CompileOptions};

/// Opaque streaming A2UI session handle for C/C++ callers.
pub struct AetherA2uiSession(Session);

thread_local! {
    static LAST_REPORT: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn set_report(text: Option<String>) {
    let text = text
        .filter(|t| !t.is_empty())
        .map(|t| CString::new(t.replace('\0', "\u{FFFD}")).unwrap_or_default());
    LAST_REPORT.with(|r| *r.borrow_mut() = text);
}

fn guarded<T>(body: impl FnOnce() -> Result<(T, String), String>) -> Option<T> {
    set_report(None);
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok((value, report))) => {
            set_report(Some(report));
            Some(value)
        }
        Ok(Err(report)) => {
            set_report(Some(report));
            None
        }
        Err(payload) => {
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            set_report(Some(format!("internal error: {what}")));
            None
        }
    }
}

/// # Safety
/// `ptr` is null or points to a NUL-terminated string that outlives `'a`.
unsafe fn text_at<'a>(ptr: *const c_char, what: &str) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err(format!("{what} is null"));
    }
    CStr::from_ptr(ptr).to_str().map_err(|_| format!("{what} is not valid UTF-8"))
}

/// # Safety
/// `ptr` is null or points to a NUL-terminated string that outlives `'a`.
unsafe fn optional_text_at<'a>(ptr: *const c_char, what: &str) -> Result<Option<&'a str>, String> {
    if ptr.is_null() {
        return Ok(None);
    }
    let s = CStr::from_ptr(ptr).to_str().map_err(|_| format!("{what} is not valid UTF-8"))?;
    Ok((!s.trim().is_empty()).then_some(s))
}

/// # Safety
/// `out_size` is valid for writes.
unsafe fn into_raw_buffer(bytes: Vec<u8>, out_size: *mut usize) -> *mut u8 {
    *out_size = bytes.len();
    let mut boxed = bytes.into_boxed_slice();
    let ptr = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    ptr
}

/// Compiles A2UI v1.0 JSON/JSONL text into serialized `UIScreen` protobuf
/// bytes.
///
/// `action_url` may be null or empty for static surfaces with no agent action
/// receiver; otherwise `action.event`s post to `action_url`. Returns the
/// serialized bytes with their length in `*out_size`, or null on failure with
/// `*out_size` set to 0 and the reason in [`aether_a2ui_last_report`].
///
/// # Safety
/// * `a2ui_src` and `route` are null or valid NUL-terminated UTF-8 strings.
/// * `action_url` is null or a valid NUL-terminated UTF-8 string.
/// * `out_size` is a valid pointer to a writable `usize`.
/// * Free the returned buffer with [`aether_a2ui_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_compile(
    a2ui_src: *const c_char,
    route: *const c_char,
    action_url: *const c_char,
    out_size: *mut usize,
) -> *mut u8 {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let bytes = guarded(|| {
        let src = unsafe { text_at(a2ui_src, "a2ui_src") }?;
        let raw_route = unsafe { text_at(route, "route") }?;
        let norm_route = normalize_route(raw_route);
        let action_url = unsafe { optional_text_at(action_url, "action_url") }?;
        let file = format!("{}.a2ui.json", norm_route.trim_start_matches('/'));
        let opts =
            CompileOptions { file: &file, route: &norm_route, action_url, ..Default::default() };
        let mut sink = DiagnosticSink::new();
        let Some(screen) = compile(src, &opts, &mut sink) else {
            return Err(sink.to_text());
        };
        if sink.total_errors > 0 {
            return Err(sink.to_text());
        }
        let bytes = screen
            .serialize()
            .map(|b| b.to_vec())
            .map_err(|e| format!("failed to serialize UIScreen: {e}"))?;
        Ok((bytes, sink.to_text()))
    });
    match bytes {
        Some(bytes) => unsafe { into_raw_buffer(bytes, out_size) },
        None => std::ptr::null_mut(),
    }
}

/// Creates a streaming A2UI [`Session`] for `route`.
///
/// `action_url` may be null or empty when actions are unwired. Returns null on
/// invalid arguments, setting [`aether_a2ui_last_report`].
///
/// # Safety
/// * `route` is null or a valid NUL-terminated UTF-8 string.
/// * `action_url` is null or a valid NUL-terminated UTF-8 string.
/// * Free the returned handle with [`aether_a2ui_session_free`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_new(
    route: *const c_char,
    action_url: *const c_char,
) -> *mut AetherA2uiSession {
    let session = guarded(|| {
        let raw_route = unsafe { text_at(route, "route") }?;
        let norm_route = normalize_route(raw_route);
        let action_url = unsafe { optional_text_at(action_url, "action_url") }?;
        let mut s = Session::new(&norm_route);
        if let Some(url) = action_url {
            s = s.with_action_url(url);
        }
        Ok((Box::new(AetherA2uiSession(s)), String::new()))
    });
    match session {
        Some(boxed) => Box::into_raw(boxed),
        None => std::ptr::null_mut(),
    }
}

/// Appends an A2UI v1.0 JSON/JSONL chunk to `session`, recompiling the surface
/// and computing the incremental `TreePatches` and `StateDelta`.
///
/// Returns the new session revision (`>= 1`) on success, or `0` on failure with
/// the reason in [`aether_a2ui_last_report`].
///
/// # Safety
/// * `session` is null or a valid pointer returned by [`aether_a2ui_session_new`].
/// * `chunk` is null or a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_push(
    session: *mut AetherA2uiSession,
    chunk: *const c_char,
) -> u64 {
    let rev = guarded(|| {
        if session.is_null() {
            return Err("session is null".to_owned());
        }
        let chunk_str = unsafe { text_at(chunk, "chunk") }?;
        let s = unsafe { &mut (*session).0 };
        let mut sink = DiagnosticSink::new();
        let Some(update) = s.push(chunk_str, &mut sink) else {
            return Err(sink.to_text());
        };
        Ok((update.revision, sink.to_text()))
    });
    rev.unwrap_or(0)
}

/// Copies the current serialized `UIScreen` bytes of `session` into a
/// caller-owned buffer.
///
/// Returns null if `session` or `out_size` is null, or if no chunk has been
/// pushed yet.
///
/// # Safety
/// * `session` is null or a valid pointer returned by [`aether_a2ui_session_new`].
/// * `out_size` is a valid pointer to a writable `usize`.
/// * Free the returned buffer with [`aether_a2ui_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_screen(
    session: *const AetherA2uiSession,
    out_size: *mut usize,
) -> *mut u8 {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let bytes = guarded(|| {
        if session.is_null() {
            return Err("session is null".to_owned());
        }
        let s = unsafe { &(*session).0 };
        if s.screen_bytes().is_empty() {
            return Err("session has no compiled screen yet".to_owned());
        }
        Ok((s.screen_bytes().to_vec(), String::new()))
    });
    match bytes {
        Some(bytes) => unsafe { into_raw_buffer(bytes, out_size) },
        None => std::ptr::null_mut(),
    }
}

/// Copies the serialized incremental `LayoutResponse` (`tree_patches`,
/// `state_delta`, `state_version`) produced by the most recent
/// [`aether_a2ui_session_push`] on `session`.
///
/// Returns null if `session` or `out_size` is null, or if no chunk has been
/// pushed yet.
///
/// # Safety
/// * `session` is null or a valid pointer returned by [`aether_a2ui_session_new`].
/// * `out_size` is a valid pointer to a writable `usize`.
/// * Free the returned buffer with [`aether_a2ui_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_patches(
    session: *const AetherA2uiSession,
    out_size: *mut usize,
) -> *mut u8 {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let bytes = guarded(|| {
        if session.is_null() {
            return Err("session is null".to_owned());
        }
        let s = unsafe { &(*session).0 };
        if s.incremental_response_bytes().is_empty() {
            return Err("session has no incremental response yet".to_owned());
        }
        Ok((s.incremental_response_bytes().to_vec(), String::new()))
    });
    match bytes {
        Some(bytes) => unsafe { into_raw_buffer(bytes, out_size) },
        None => std::ptr::null_mut(),
    }
}

/// Clears all messages, screen bytes, and patches from `session`. Null is
/// ignored.
///
/// # Safety
/// `session` is null or a valid pointer returned by [`aether_a2ui_session_new`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_reset(session: *mut AetherA2uiSession) {
    if !session.is_null() {
        unsafe { (*session).0.reset() };
    }
}

/// Frees a session created by [`aether_a2ui_session_new`]. Null is ignored.
///
/// # Safety
/// `session` is null or a pointer returned by [`aether_a2ui_session_new`], not
/// yet freed.
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_session_free(session: *mut AetherA2uiSession) {
    if !session.is_null() {
        drop(unsafe { Box::from_raw(session) });
    }
}

/// Rebuilds an A2UI v1.0 client-to-server `action` JSON message from the JSON
/// parameters posted by a compiled `SERVER_ACTION`.
///
/// When `out_route` is non-null, `*out_route` receives a newly allocated
/// NUL-terminated string holding the normalized route (`__a2ui_route`), freed
/// with [`aether_a2ui_free_string`]. Returns the serialized v1.0 `action` JSON
/// string, or null on failure with the reason in [`aether_a2ui_last_report`].
///
/// # Safety
/// * `params_json` is null or a valid NUL-terminated UTF-8 string.
/// * `out_route` is null or a valid pointer to a writable `*mut c_char`.
/// * Free the returned string (and `*out_route`, if non-null) with [`aether_a2ui_free_string`].
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_action_message(
    params_json: *const c_char,
    out_route: *mut *mut c_char,
) -> *mut c_char {
    if !out_route.is_null() {
        unsafe { *out_route = std::ptr::null_mut() };
    }
    let built = guarded(|| {
        let raw = unsafe { text_at(params_json, "params_json") }?;
        let env = action_message(raw)?;
        let json_c =
            CString::new(env.json).map_err(|_| "action JSON contained a NUL byte".to_owned())?;
        let route_c =
            CString::new(env.route).map_err(|_| "route contained a NUL byte".to_owned())?;
        Ok(((json_c, route_c), String::new()))
    });
    match built {
        Some((json_c, route_c)) => {
            if !out_route.is_null() {
                unsafe { *out_route = route_c.into_raw() };
            }
            json_c.into_raw()
        }
        None => std::ptr::null_mut(),
    }
}

/// Returns the diagnostics or failure message from the last `aether_a2ui_*`
/// call on this thread, or null when the last call succeeded without findings.
///
/// Free the returned string with [`aether_a2ui_free_string`].
#[no_mangle]
pub extern "C" fn aether_a2ui_last_report() -> *mut c_char {
    LAST_REPORT.with(|r| match &*r.borrow() {
        Some(text) => text.clone().into_raw(),
        None => std::ptr::null_mut(),
    })
}

/// Frees a byte buffer returned by [`aether_a2ui_compile`],
/// [`aether_a2ui_session_screen`], or [`aether_a2ui_session_patches`]. Null is
/// ignored.
///
/// # Safety
/// `ptr` is null or a pointer returned by one of this module's buffer-returning
/// functions with length `size`, not yet freed.
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_free_buffer(ptr: *mut u8, size: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, size)) });
    }
}

/// Frees a C string returned by [`aether_a2ui_action_message`] or
/// [`aether_a2ui_last_report`]. Null is ignored.
///
/// # Safety
/// `ptr` is null or a pointer returned by one of this module's string-returning
/// functions, not yet freed.
#[no_mangle]
pub unsafe extern "C" fn aether_a2ui_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{LayoutResponse, UIScreen};
    use protobuf::Parse as _;

    fn report() -> Option<String> {
        let ptr = aether_a2ui_last_report();
        if ptr.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { aether_a2ui_free_string(ptr) };
        Some(text)
    }

    const SURFACE: &str = r#"[
        {"version":"v1.0","createSurface":{"surfaceId":"main","catalogId":"https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"}},
        {"version":"v1.0","updateComponents":{"surfaceId":"main","components":[
            {"id":"root","component":"Column","children":["title","btn"]},
            {"id":"title","component":"Text","text":{"@path":"/heading"}},
            {"id":"btn","component":"Button","child":"btn_lbl","action":{"event":{"name":"book","context":{"item":"Table 1"}}}},
            {"id":"btn_lbl","component":"Text","text":"Book"}
        ]}},
        {"version":"v1.0","updateDataModel":{"surfaceId":"main","value":{"heading":"Welcome"}}}
    ]"#;

    #[test]
    fn compile_entry_point_serializes_screen_and_wires_action_url() {
        let src = CString::new(SURFACE).unwrap();
        let route = CString::new("/restaurants").unwrap();
        let action_url = CString::new("/api/a2ui").unwrap();
        let mut size = 0usize;
        unsafe {
            let ptr =
                aether_a2ui_compile(src.as_ptr(), route.as_ptr(), action_url.as_ptr(), &mut size);
            assert!(!ptr.is_null() && size > 0);
            assert_eq!(report(), None);
            let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
            aether_a2ui_free_buffer(ptr, size);
            let screen = UIScreen::parse(&bytes).unwrap();
            assert_eq!(screen.screen_id().to_str().unwrap(), "/restaurants");
        }
    }

    #[test]
    fn compile_without_action_url_reports_unwired_action_suggestion() {
        let src = CString::new(SURFACE).unwrap();
        let route = CString::new("/restaurants").unwrap();
        let mut size = 0usize;
        unsafe {
            let ptr =
                aether_a2ui_compile(src.as_ptr(), route.as_ptr(), std::ptr::null(), &mut size);
            assert!(!ptr.is_null() && size > 0);
            let rep = report().expect("unwired action note should be reported");
            assert!(rep.contains("A2UI1021"), "{rep}");
            aether_a2ui_free_buffer(ptr, size);
        }
    }

    #[test]
    fn session_lifecycle_produces_screen_and_incremental_patches() {
        let route = CString::new("restaurants").unwrap();
        let action_url = CString::new("/api/a2ui").unwrap();
        let chunk1 = CString::new(SURFACE).unwrap();
        let chunk2 = CString::new(
            r#"{"version":"v1.0","updateDataModel":{"surfaceId":"main","path":"/heading","value":"Updated"}}"#,
        )
        .unwrap();
        unsafe {
            let session = aether_a2ui_session_new(route.as_ptr(), action_url.as_ptr());
            assert!(!session.is_null());

            // Before any push, screen and patches return null with a report.
            let mut size = 9usize;
            assert!(aether_a2ui_session_screen(session, &mut size).is_null());
            assert_eq!(size, 0);
            assert!(report().unwrap().contains("no compiled screen"));
            assert!(aether_a2ui_session_patches(session, &mut size).is_null());

            let rev1 = aether_a2ui_session_push(session, chunk1.as_ptr());
            assert_eq!(rev1, 1);
            let screen_ptr = aether_a2ui_session_screen(session, &mut size);
            assert!(!screen_ptr.is_null() && size > 0);
            let screen = UIScreen::parse(std::slice::from_raw_parts(screen_ptr, size)).unwrap();
            assert_eq!(screen.screen_id().to_str().unwrap(), "/restaurants");
            aether_a2ui_free_buffer(screen_ptr, size);

            let rev2 = aether_a2ui_session_push(session, chunk2.as_ptr());
            assert_eq!(rev2, 2);
            let patches_ptr = aether_a2ui_session_patches(session, &mut size);
            assert!(!patches_ptr.is_null() && size > 0);
            let resp =
                LayoutResponse::parse(std::slice::from_raw_parts(patches_ptr, size)).unwrap();
            assert_eq!(resp.state_version().to_str().unwrap(), "2");
            assert_eq!(resp.state_delta().operations().len(), 1);
            aether_a2ui_free_buffer(patches_ptr, size);

            aether_a2ui_session_reset(session);
            assert!(aether_a2ui_session_screen(session, &mut size).is_null());
            aether_a2ui_session_free(session);
        }
    }

    #[test]
    fn action_message_entry_point_returns_json_and_normalized_route() {
        let params = CString::new(
            r#"{"__a2ui_route":"restaurants","__a2ui_surface":"main","__a2ui_event":"book","__a2ui_source":"btn","guests":2}"#,
        )
        .unwrap();
        let mut route_out: *mut c_char = std::ptr::null_mut();
        unsafe {
            let msg_ptr = aether_a2ui_action_message(params.as_ptr(), &mut route_out);
            assert!(!msg_ptr.is_null());
            assert!(!route_out.is_null());
            let route_str = CStr::from_ptr(route_out).to_str().unwrap().to_owned();
            let msg_str = CStr::from_ptr(msg_ptr).to_str().unwrap().to_owned();
            aether_a2ui_free_string(route_out);
            aether_a2ui_free_string(msg_ptr);
            assert_eq!(route_str, "/restaurants");
            assert!(msg_str.contains("\"name\":\"book\""), "{msg_str}");
            assert!(msg_str.contains("\"guests\":2"), "{msg_str}");
        }
    }

    #[test]
    fn null_invalid_and_panicking_inputs_are_caught_cleanly() {
        let mut size = 7usize;
        unsafe {
            assert!(aether_a2ui_compile(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                &mut size
            )
            .is_null());
            assert_eq!(size, 0);
            assert_eq!(report().as_deref(), Some("a2ui_src is null"));

            let bad_json = CString::new("{unclosed").unwrap();
            let route = CString::new("/r").unwrap();
            assert!(aether_a2ui_compile(
                bad_json.as_ptr(),
                route.as_ptr(),
                std::ptr::null(),
                &mut size
            )
            .is_null());
            assert!(report().unwrap().contains("A2UI1001"));

            assert!(aether_a2ui_session_new(std::ptr::null(), std::ptr::null()).is_null());
            assert_eq!(report().as_deref(), Some("route is null"));
            assert_eq!(aether_a2ui_session_push(std::ptr::null_mut(), route.as_ptr()), 0);
            assert_eq!(report().as_deref(), Some("session is null"));

            assert!(aether_a2ui_action_message(bad_json.as_ptr(), std::ptr::null_mut()).is_null());
            assert!(report().unwrap().contains("invalid action params JSON"));

            aether_a2ui_session_reset(std::ptr::null_mut());
            aether_a2ui_session_free(std::ptr::null_mut());
            aether_a2ui_free_buffer(std::ptr::null_mut(), 0);
            aether_a2ui_free_string(std::ptr::null_mut());
        }

        let caught: Option<()> = guarded(|| panic!("ffi panic test"));
        assert!(caught.is_none());
        assert_eq!(report().as_deref(), Some("internal error: ffi panic test"));
    }

    #[test]
    fn endpoints_config_stamps_transport_timeout_and_auth_on_server_actions() {
        let cfg_json = serde_json::json!({
            "default": { "timeout_ms": 45000, "auth": "session" },
            "routes": {
                "/api/a2ui": { "mobile": "grpc", "origin": "https://agent.example.com" }
            }
        });
        let ep = aether_common::endpoints::EndpointsConfig::from_json(&cfg_json).unwrap();
        let mut sink = DiagnosticSink::new();
        let screen = crate::compile(
            SURFACE,
            &CompileOptions {
                route: "/restaurants",
                action_url: Some("/api/a2ui"),
                endpoints: Some(&ep),
                ..Default::default()
            },
            &mut sink,
        )
        .unwrap();
        let content = screen.root().children().get(0).unwrap();
        let col = content.children().get(0).unwrap();
        let btn = col.children().get(1).unwrap();
        let sap = btn.actions().get(0).unwrap().commands().get(0).unwrap().server_action_params();
        assert_eq!(sap.url().to_str().unwrap(), "/api/a2ui");
        assert_eq!(sap.mobile_transport(), layout_rust_proto::ActionTransport::Grpc);
        assert_eq!(sap.web_transport(), layout_rust_proto::ActionTransport::Unspecified);
        assert_eq!(
            sap.grpc_path().to_str().unwrap(),
            "/aetherux.protocol.AetherActionService/SubmitAction"
        );
        assert_eq!(sap.endpoint_origin().to_str().unwrap(), "https://agent.example.com");
        assert_eq!(sap.timeout_ms(), 45000);
        assert_eq!(sap.auth(), layout_rust_proto::EndpointAuth::Session);
    }
}
