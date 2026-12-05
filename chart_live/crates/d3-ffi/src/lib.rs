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

//! Foreign-function interface (`include/d3_live.h`) and Android JNI bindings for standalone
//! (non-Aether) mobile and native hosts embedding D3-Live.
//!
//! Every `extern` entry point catches panics and validates pointer/length pairs so malformed
//! scripts or host inputs never unwind across the FFI boundary.

#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::OnceCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Mutex, OnceLock};

use d3_live::{D3Engine, D3Output, D3Patch, Diagnostic, EngineOptions, InputEvent, RunRequest};
use serde_json::{json, Value};

#[cfg(feature = "jni")]
mod jni;

/// Theme flags (low two bits).
pub const THEME_LIGHT: u32 = 0;
pub const THEME_DARK: u32 = 1;
pub const THEME_AUTO: u32 = 2;

/// Output selectors for [`d3_live_result_data`].
pub const OUTPUT_SVG: u32 = 0;
pub const OUTPUT_CL2D: u32 = 1;
pub const OUTPUT_AE2D: u32 = 2;
pub const OUTPUT_REPORT_JSON: u32 = 3;

enum WorkerJob {
    Render(RunRequest, mpsc::SyncSender<Result<D3Output, Diagnostic>>),
    Dispatch(String, InputEvent, mpsc::SyncSender<Result<D3Patch, Diagnostic>>),
}

fn shared_worker() -> &'static Mutex<mpsc::Sender<WorkerJob>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<WorkerJob>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<WorkerJob>();
        std::thread::Builder::new()
            .name("d3-live-worker".into())
            .spawn(move || {
                let mut engine: Option<D3Engine> = None;
                while let Ok(job) = rx.recv() {
                    if engine.is_none() {
                        match D3Engine::new(EngineOptions::default()) {
                            Ok(eng) => engine = Some(eng),
                            Err(e) => {
                                let diag = Diagnostic::error("DL100", e.to_string());
                                match job {
                                    WorkerJob::Render(_, reply) => {
                                        let _ = reply.send(Err(diag));
                                    }
                                    WorkerJob::Dispatch(_, _, reply) => {
                                        let _ = reply.send(Err(diag));
                                    }
                                }
                                continue;
                            }
                        }
                    }
                    let eng = engine.as_mut().expect("engine initialized");
                    match job {
                        WorkerJob::Render(req, reply) => {
                            let _ = reply.send(eng.run(&req));
                        }
                        WorkerJob::Dispatch(sid, ev, reply) => {
                            let _ = reply.send(eng.dispatch(&sid, &ev));
                        }
                    }
                }
            })
            .expect("spawn d3-live-worker");
        Mutex::new(tx)
    })
}

/// Opaque stateful engine wrapper for C/Swift callers.
pub struct D3LiveEngineHandle {
    engine: D3Engine,
}

enum ResultPayload {
    Rendered(Box<D3Output>),
    Patched(Box<D3Patch>),
    Failed { report_json: String },
}

/// Opaque rendered result caching lazily encoded outputs.
pub struct D3LiveResult {
    payload: ResultPayload,
    svg: OnceCell<Vec<u8>>,
    cl2d: OnceCell<Vec<u8>>,
    ae2d: OnceCell<Vec<u8>>,
    report: OnceCell<Vec<u8>>,
}

impl D3LiveResult {
    fn from_output(out: D3Output) -> Self {
        Self {
            payload: ResultPayload::Rendered(Box::new(out)),
            svg: OnceCell::new(),
            cl2d: OnceCell::new(),
            ae2d: OnceCell::new(),
            report: OnceCell::new(),
        }
    }

    fn from_patch(patch: D3Patch) -> Self {
        Self {
            payload: ResultPayload::Patched(Box::new(patch)),
            svg: OnceCell::new(),
            cl2d: OnceCell::new(),
            ae2d: OnceCell::new(),
            report: OnceCell::new(),
        }
    }

    fn from_error(diag: Diagnostic) -> Self {
        let report_json = json!({
            "ok": false,
            "drawn": false,
            "width": 0.0,
            "height": 0.0,
            "itemCount": 0,
            "hits": [],
            "emitted": [],
            "diagnostics": [diag.to_json()],
        })
        .to_string();
        Self {
            payload: ResultPayload::Failed { report_json },
            svg: OnceCell::new(),
            cl2d: OnceCell::new(),
            ae2d: OnceCell::new(),
            report: OnceCell::new(),
        }
    }

    /// Whether the script compiled and produced a chart scene.
    pub fn ok(&self) -> bool {
        !matches!(self.payload, ResultPayload::Failed { .. })
    }

    /// Encoded output bytes for `output`, or `None` for an unknown selector.
    pub fn data(&self, output: u32) -> Option<&[u8]> {
        match &self.payload {
            ResultPayload::Rendered(out) => Some(match output {
                OUTPUT_SVG => self.svg.get_or_init(|| out.svg().as_bytes().to_vec()),
                OUTPUT_CL2D => self.cl2d.get_or_init(|| out.cl2d()),
                OUTPUT_AE2D => self.ae2d.get_or_init(|| out.ae2d()),
                OUTPUT_REPORT_JSON => {
                    self.report.get_or_init(|| out.report_json().into_bytes())
                }
                _ => return None,
            }),
            ResultPayload::Patched(patch) => Some(match output {
                OUTPUT_SVG => self.svg.get_or_init(|| patch.svg_markup.as_bytes().to_vec()),
                OUTPUT_CL2D => self.cl2d.get_or_init(|| patch.scene.to_cl2d()),
                OUTPUT_AE2D => self.ae2d.get_or_init(|| patch.scene.to_ae2d()),
                OUTPUT_REPORT_JSON => self.report.get_or_init(|| {
                    json!({
                        "ok": true,
                        "drawn": true,
                        "mutated": patch.mutated,
                        "sceneId": patch.d3_scene.scene_id,
                        "width": patch.d3_scene.width,
                        "height": patch.d3_scene.height,
                        "itemCount": patch.scene.items.len(),
                        "hit": patch.hit.as_ref().map(d3_live::D3Pick::to_json),
                        "hits": patch.d3_scene.picks.iter().map(d3_live::D3Pick::to_json).collect::<Vec<_>>(),
                        "diagnostics": patch.diagnostics.iter().map(Diagnostic::to_json).collect::<Vec<_>>(),
                        "emitted": patch.emitted.iter().map(|e| json!({"name": e.name, "payload": e.payload})).collect::<Vec<_>>(),
                    })
                    .to_string()
                    .into_bytes()
                }),
                _ => return None,
            }),
            ResultPayload::Failed { report_json } => Some(match output {
                OUTPUT_SVG => self.svg.get_or_init(Vec::new),
                OUTPUT_CL2D => self.cl2d.get_or_init(Vec::new),
                OUTPUT_AE2D => self.ae2d.get_or_init(Vec::new),
                OUTPUT_REPORT_JSON => {
                    self.report.get_or_init(|| report_json.as_bytes().to_vec())
                }
                _ => return None,
            }),
        }
    }
}

fn theme_name(flags: u32) -> &'static str {
    match flags & 0b11 {
        THEME_DARK => "dark",
        THEME_AUTO => "auto",
        _ => "light",
    }
}

fn build_request(
    code: &[u8],
    data_json: &[u8],
    width: u32,
    height: u32,
    flags: u32,
) -> Result<RunRequest, Diagnostic> {
    let code_str = String::from_utf8_lossy(code).into_owned();
    let data_val = if data_json.is_empty() {
        Value::Array(Vec::new())
    } else {
        serde_json::from_slice::<Value>(data_json)
            .map_err(|e| Diagnostic::error("DL100", format!("Invalid data JSON: {e}")))?
    };
    let w = if width == 0 { 640 } else { width };
    let h = if height == 0 { 400 } else { height };
    Ok(RunRequest::new(code_str).with_data(data_val).with_size(w, h).with_theme(theme_name(flags)))
}

/// Renders UTF-8 `code` and optional `data_json` using the shared warm [`D3Engine`] worker.
pub fn render_with_thread_engine(
    code: &[u8],
    data_json: &[u8],
    width: u32,
    height: u32,
    flags: u32,
) -> D3LiveResult {
    let req = match build_request(code, data_json, width, height, flags) {
        Ok(r) => r,
        Err(diag) => return D3LiveResult::from_error(diag),
    };
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    {
        let Ok(guard) = shared_worker().lock() else {
            return D3LiveResult::from_error(Diagnostic::error("DL100", "worker mutex poisoned"));
        };
        if guard.send(WorkerJob::Render(req, reply_tx)).is_err() {
            return D3LiveResult::from_error(Diagnostic::error("DL100", "worker stopped"));
        }
    }
    match reply_rx.recv() {
        Ok(Ok(out)) => D3LiveResult::from_output(out),
        Ok(Err(diag)) => D3LiveResult::from_error(diag),
        Err(e) => D3LiveResult::from_error(Diagnostic::error("DL100", e.to_string())),
    }
}

/// Dispatches an event JSON payload against a mounted scene on the shared warm [`D3Engine`] worker.
pub fn dispatch_with_thread_engine(scene_id: &[u8], event_json: &[u8]) -> D3LiveResult {
    let sid = String::from_utf8_lossy(scene_id).into_owned();
    let event = match serde_json::from_slice::<Value>(event_json)
        .map_err(|e| format!("Invalid event JSON: {e}"))
        .and_then(|v| InputEvent::from_json(&v))
    {
        Ok(ev) => ev,
        Err(msg) => return D3LiveResult::from_error(Diagnostic::error("DL100", msg)),
    };
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    {
        let Ok(guard) = shared_worker().lock() else {
            return D3LiveResult::from_error(Diagnostic::error("DL100", "worker mutex poisoned"));
        };
        if guard.send(WorkerJob::Dispatch(sid, event, reply_tx)).is_err() {
            return D3LiveResult::from_error(Diagnostic::error("DL100", "worker stopped"));
        }
    }
    match reply_rx.recv() {
        Ok(Ok(patch)) => D3LiveResult::from_patch(patch),
        Ok(Err(diag)) => D3LiveResult::from_error(diag),
        Err(e) => D3LiveResult::from_error(Diagnostic::error("DL100", e.to_string())),
    }
}

unsafe fn slice_or_empty<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() {
        None
    } else {
        // SAFETY: caller guarantees `ptr` points to `len` readable bytes when non-null and `len >
        // 0`.
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

/// Allocates a stateful [`D3LiveEngineHandle`]. Free with [`d3_live_engine_free`].
#[no_mangle]
pub extern "C" fn d3_live_engine_new() -> *mut D3LiveEngineHandle {
    catch_unwind(|| match D3Engine::new(EngineOptions::default()) {
        Ok(engine) => Box::into_raw(Box::new(D3LiveEngineHandle { engine })),
        Err(_) => std::ptr::null_mut(),
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Frees an engine handle allocated by [`d3_live_engine_new`].
///
/// # Safety
///
/// `engine` must be null or a live pointer returned by [`d3_live_engine_new`], freed at most once.
#[no_mangle]
pub unsafe extern "C" fn d3_live_engine_free(engine: *mut D3LiveEngineHandle) {
    if !engine.is_null() {
        // SAFETY: caller guarantees `engine` came from `Box::into_raw` and is freed once.
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// Renders UTF-8 D3 script source using the thread-local warm engine.
///
/// # Safety
///
/// `code` and `data_json` must point to `code_len` and `data_len` readable bytes respectively
/// (either pointer may be null when its corresponding length is 0).
#[no_mangle]
pub unsafe extern "C" fn d3_live_render(
    code: *const u8,
    code_len: usize,
    data_json: *const u8,
    data_len: usize,
    width: u32,
    height: u32,
    flags: u32,
) -> *mut D3LiveResult {
    // SAFETY: validated for null + zero-len inside `slice_or_empty`.
    let Some(code_bytes) = (unsafe { slice_or_empty(code, code_len) }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: validated for null + zero-len inside `slice_or_empty`.
    let Some(data_bytes) = (unsafe { slice_or_empty(data_json, data_len) }) else {
        return std::ptr::null_mut();
    };
    catch_unwind(|| {
        Box::into_raw(Box::new(render_with_thread_engine(
            code_bytes, data_bytes, width, height, flags,
        )))
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Renders UTF-8 D3 script source on an explicit [`D3LiveEngineHandle`].
///
/// # Safety
///
/// `engine` must be a valid pointer from [`d3_live_engine_new`]; `code` and `data_json` must be
/// valid for their byte lengths.
#[no_mangle]
pub unsafe extern "C" fn d3_live_engine_render(
    engine: *mut D3LiveEngineHandle,
    code: *const u8,
    code_len: usize,
    data_json: *const u8,
    data_len: usize,
    width: u32,
    height: u32,
    flags: u32,
) -> *mut D3LiveResult {
    // SAFETY: caller guarantees `engine` is null or live and exclusively accessed.
    let Some(handle) = (unsafe { engine.as_mut() }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: caller guarantees `code` points to `code_len` readable bytes.
    let Some(code_bytes) = (unsafe { slice_or_empty(code, code_len) }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: caller guarantees `data_json` points to `data_len` readable bytes.
    let Some(data_bytes) = (unsafe { slice_or_empty(data_json, data_len) }) else {
        return std::ptr::null_mut();
    };
    catch_unwind(AssertUnwindSafe(|| {
        let res = match build_request(code_bytes, data_bytes, width, height, flags) {
            Ok(req) => match handle.engine.run(&req) {
                Ok(out) => D3LiveResult::from_output(out),
                Err(diag) => D3LiveResult::from_error(diag),
            },
            Err(diag) => D3LiveResult::from_error(diag),
        };
        Box::into_raw(Box::new(res))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Dispatches a JSON `InputEvent` to `scene_id` on an explicit [`D3LiveEngineHandle`].
///
/// # Safety
///
/// `engine` must be a valid pointer from [`d3_live_engine_new`]; `scene_id` and `event_json` must
/// be valid for their byte lengths.
#[no_mangle]
pub unsafe extern "C" fn d3_live_engine_dispatch(
    engine: *mut D3LiveEngineHandle,
    scene_id: *const u8,
    scene_id_len: usize,
    event_json: *const u8,
    event_json_len: usize,
) -> *mut D3LiveResult {
    // SAFETY: caller guarantees `engine` is null or live and exclusively accessed.
    let Some(handle) = (unsafe { engine.as_mut() }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: caller guarantees `scene_id` points to `scene_id_len` readable bytes.
    let Some(sid_bytes) = (unsafe { slice_or_empty(scene_id, scene_id_len) }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: caller guarantees `event_json` points to `event_json_len` readable bytes.
    let Some(ev_bytes) = (unsafe { slice_or_empty(event_json, event_json_len) }) else {
        return std::ptr::null_mut();
    };
    catch_unwind(AssertUnwindSafe(|| {
        let sid = String::from_utf8_lossy(sid_bytes);
        let res = match serde_json::from_slice::<Value>(ev_bytes)
            .map_err(|e| e.to_string())
            .and_then(|v| InputEvent::from_json(&v))
        {
            Ok(ev) => match handle.engine.dispatch(&sid, &ev) {
                Ok(patch) => D3LiveResult::from_patch(patch),
                Err(diag) => D3LiveResult::from_error(diag),
            },
            Err(msg) => D3LiveResult::from_error(Diagnostic::error("DL100", msg)),
        };
        Box::into_raw(Box::new(res))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Returns `1` if compiled cleanly, `0` if compilation reported errors, or `-1` if `result` is
/// null.
///
/// # Safety
///
/// `result` must be null or a live [`D3LiveResult`] pointer.
#[no_mangle]
pub unsafe extern "C" fn d3_live_result_ok(result: *const D3LiveResult) -> i32 {
    // SAFETY: caller guarantees `result` is null or live.
    match unsafe { result.as_ref() } {
        Some(r) => i32::from(r.ok()),
        None => -1,
    }
}

/// Returns the encoded bytes of `output` (`D3_LIVE_OUTPUT_*`), writing the length to `*out_len`.
///
/// # Safety
///
/// `result` must be null or live; `out_len` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn d3_live_result_data(
    result: *const D3LiveResult,
    output: u32,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: caller guarantees `result` is null or live.
    let data = unsafe { result.as_ref() }
        .and_then(|r| catch_unwind(AssertUnwindSafe(|| r.data(output))).ok().flatten());
    let (ptr, len) = data.map_or((std::ptr::null(), 0), |d| (d.as_ptr(), d.len()));
    if !out_len.is_null() {
        // SAFETY: caller guarantees `out_len` is writable.
        unsafe { *out_len = len };
    }
    ptr
}

/// Frees a [`D3LiveResult`]. Null is ignored.
///
/// # Safety
///
/// `result` must be null or a live pointer returned by `d3_live_render` / `d3_live_engine_*`,
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn d3_live_result_free(result: *mut D3LiveResult) {
    if !result.is_null() {
        // SAFETY: caller guarantees `result` came from `Box::into_raw` and is freed once.
        drop(unsafe { Box::from_raw(result) });
    }
}

/// Runs a chart-live AI helper: a JSON request in, a JSON reply out (`chart_live_ai::ffi_call`:
/// `select`, `edit_messages`, `repair_message`, `extract_code`, `check_constraints`,
/// `build_request`, `parse_response`, `voice_setup`, `tool_action`, ...). Makes no network
/// calls. Returns a buffer of `*out_len` bytes to free with [`d3_live_bytes_free`], or null.
///
/// # Safety
///
/// `request` must point to `request_len` readable bytes; `out_len` must be writable.
#[no_mangle]
pub unsafe extern "C" fn d3_live_ai_call(
    request: *const u8,
    request_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if request.is_null() || out_len.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: caller guarantees `request` points to `request_len` bytes.
    let req = unsafe { std::slice::from_raw_parts(request, request_len) };
    let reply = catch_unwind(|| chart_live_ai::ffi_call(&String::from_utf8_lossy(req)))
        .unwrap_or_else(|_| r#"{"error":"internal error"}"#.to_string());
    let boxed = reply.into_bytes().into_boxed_slice();
    // SAFETY: caller guarantees `out_len` is writable.
    unsafe { *out_len = boxed.len() };
    Box::into_raw(boxed).cast::<u8>()
}

/// Frees a buffer returned by [`d3_live_ai_call`]. Null is ignored.
///
/// # Safety
///
/// `ptr` and `len` must come from one `d3_live_ai_call`, freed at most once.
#[no_mangle]
pub unsafe extern "C" fn d3_live_bytes_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: caller guarantees `ptr`/`len` came from `Box::into_raw` of a boxed slice.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

/// NUL-terminated library version string.
#[no_mangle]
pub extern "C" fn d3_live_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_output(res: *const D3LiveResult, sel: u32) -> Vec<u8> {
        let mut len = 0usize;
        // SAFETY: `res` is live in test scope and `len` is writable.
        let ptr = unsafe { d3_live_result_data(res, sel, &mut len) };
        if ptr.is_null() || len == 0 {
            return Vec::new();
        }
        // SAFETY: `ptr` points to `len` valid bytes owned by `res`.
        unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
    }

    #[test]
    fn renders_chart_and_dispatches_via_c_abi() {
        let code = br#"
            svg.selectAll("rect").data(data).join("rect")
              .attr("id", d => d.k)
              .attr("x", (_, i) => i * 50).attr("y", 10)
              .attr("width", 40).attr("height", 60)
              .attr("fill", "steelblue")
              .on("click", function(_, d) {
                d3.select(this).attr("fill", "crimson");
                emit("barClick", d.k);
              });
        "#;
        let data = br#"[{"k":"A"},{"k":"B"}]"#;

        let handle = d3_live_engine_new();
        assert!(!handle.is_null());

        // SAFETY: pointers and lengths match local stack slices.
        let res = unsafe {
            d3_live_engine_render(
                handle,
                code.as_ptr(),
                code.len(),
                data.as_ptr(),
                data.len(),
                200,
                100,
                THEME_LIGHT,
            )
        };
        assert!(!res.is_null());
        // SAFETY: `res` is live.
        assert_eq!(unsafe { d3_live_result_ok(res) }, 1);
        let svg = String::from_utf8(read_output(res, OUTPUT_SVG)).unwrap();
        assert!(svg.contains("<svg"));
        assert!(read_output(res, OUTPUT_CL2D).starts_with(b"CL2D"));
        assert!(read_output(res, OUTPUT_AE2D).starts_with(b"AE2D"));
        let rep: Value = serde_json::from_slice(&read_output(res, OUTPUT_REPORT_JSON)).unwrap();
        assert_eq!(rep["ok"], true);
        let sid = rep["sceneId"].as_str().unwrap().as_bytes().to_vec();
        // SAFETY: `res` freed once.
        unsafe { d3_live_result_free(res) };

        let ev = br#"{"type":"click","x":20,"y":30}"#;
        // SAFETY: `handle`, `sid`, and `ev` are valid.
        let patch_res = unsafe {
            d3_live_engine_dispatch(handle, sid.as_ptr(), sid.len(), ev.as_ptr(), ev.len())
        };
        assert!(!patch_res.is_null());
        let patch_rep: Value =
            serde_json::from_slice(&read_output(patch_res, OUTPUT_REPORT_JSON)).unwrap();
        assert_eq!(patch_rep["hit"]["id"], "A");
        assert_eq!(patch_rep["emitted"][0]["payload"], "A");

        // SAFETY: free resources once.
        unsafe {
            d3_live_result_free(patch_res);
            d3_live_engine_free(handle);
        }
    }

    #[test]
    fn handles_null_and_syntax_errors_without_crashing() {
        // SAFETY: testing null guards explicitly.
        unsafe {
            assert!(d3_live_render(std::ptr::null(), 5, std::ptr::null(), 0, 300, 200, 0).is_null());
            assert_eq!(d3_live_result_ok(std::ptr::null()), -1);
            d3_live_result_free(std::ptr::null_mut());
            d3_live_engine_free(std::ptr::null_mut());
        }

        let bad = b"const x = {{{;";
        // SAFETY: `bad` slice is valid.
        let res = unsafe {
            d3_live_render(bad.as_ptr(), bad.len(), std::ptr::null(), 0, 300, 200, THEME_DARK)
        };
        assert!(!res.is_null());
        // SAFETY: `res` is live.
        assert_eq!(unsafe { d3_live_result_ok(res) }, 0);
        let rep: Value = serde_json::from_slice(&read_output(res, OUTPUT_REPORT_JSON)).unwrap();
        assert_eq!(rep["ok"], false);
        assert_eq!(rep["diagnostics"][0]["code"], "DL101");
        // SAFETY: `res` freed once.
        unsafe { d3_live_result_free(res) };
    }

    #[test]
    fn ai_call_round_trips_json() {
        let req = br#"{"op":"select","picks":[{"id":"a","label":"Alpha"},{"id":"b","label":"Beta"}],"query":"alpha"}"#;
        let mut len = 0usize;
        // SAFETY: `req` is readable and `len` writable.
        let ptr = unsafe { d3_live_ai_call(req.as_ptr(), req.len(), &mut len) };
        assert!(!ptr.is_null());
        // SAFETY: `ptr` points to `len` bytes until freed below.
        let reply: serde_json::Value = serde_json::from_slice(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap();
        // SAFETY: `ptr`/`len` came from `d3_live_ai_call`.
        unsafe { d3_live_bytes_free(ptr, len) };
        assert_eq!(reply["ids"], serde_json::json!(["a"]));
    }
}
