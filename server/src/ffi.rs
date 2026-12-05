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

//! C ABI bindings for embedding `aether_server_lib` in C, C++, Go, and JVM hosts.

use crate::{LayoutProvider, Mode, ProvidedLayout, RequestParts, Server};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

thread_local! {
    static LAST_SERVER_REPORT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn set_last_report(msg: impl Into<String>) {
    let s = msg.into();
    LAST_SERVER_REPORT.with(|cell| {
        *cell.borrow_mut() = s;
    });
}

fn clear_last_report() {
    set_last_report(String::new());
}

pub struct AetherServer {
    pub(crate) inner: Server,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AetherServerMode {
    Development = 0,
    Production = 1,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AetherHeader {
    pub name: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AetherHttpRequest {
    pub method: *const c_char,
    pub uri: *const c_char,
    pub headers: *const AetherHeader,
    pub headers_len: usize,
    pub body: *const u8,
    pub body_len: usize,
}

#[repr(C)]
#[derive(Debug)]
pub struct AetherHttpResponse {
    pub status: u16,
    pub headers: *mut AetherHeader,
    pub headers_len: usize,
    pub body: *mut u8,
    pub body_len: usize,
}

#[repr(C)]
pub struct AetherProvidedLayout {
    pub screen_bytes: *mut u8,
    pub screen_len: usize,
    pub cache_key: *mut c_char,
    pub context: *mut c_void,
    pub free_fn: Option<
        unsafe extern "C" fn(
            context: *mut c_void,
            screen_bytes: *mut u8,
            screen_len: usize,
            cache_key: *mut c_char,
        ),
    >,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AetherLayoutProviderVTable {
    pub user_data: *mut c_void,
    pub layout_fn: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            route: *const c_char,
            request: *const AetherHttpRequest,
            out_layout: *mut AetherProvidedLayout,
        ) -> bool,
    >,
    pub release_fn: Option<unsafe extern "C" fn(user_data: *mut c_void)>,
}

struct CLayoutProvider {
    vtable: AetherLayoutProviderVTable,
}

// Safety: C/C++ callers registering `AetherLayoutProviderVTable` contract that `user_data`
// and `layout_fn` are thread-safe across concurrent server requests.
unsafe impl Send for CLayoutProvider {}
unsafe impl Sync for CLayoutProvider {}

impl Drop for CLayoutProvider {
    fn drop(&mut self) {
        if let Some(release_fn) = self.vtable.release_fn {
            unsafe {
                release_fn(self.vtable.user_data);
            }
        }
    }
}

impl LayoutProvider for CLayoutProvider {
    fn layout(&self, route: &str, req: &RequestParts) -> Option<ProvidedLayout> {
        let layout_fn = self.vtable.layout_fn?;
        let c_route = CString::new(route).ok()?;
        let c_method = CString::new("GET").ok()?;
        let uri_str = match &req.query {
            Some(q) if !q.is_empty() => format!("{}?{}", req.route, q),
            _ => req.route.clone(),
        };
        let c_uri = CString::new(uri_str).ok()?;

        let mut c_header_Arena: Vec<(CString, CString)> = Vec::with_capacity(req.headers.len());
        for (k, v) in &req.headers {
            if let (Ok(ck), Ok(cv)) = (CString::new(k.as_str()), CString::new(v.as_str())) {
                c_header_Arena.push((ck, cv));
            }
        }
        let c_headers: Vec<AetherHeader> = c_header_Arena
            .iter()
            .map(|(k, v)| AetherHeader { name: k.as_ptr(), value: v.as_ptr() })
            .collect();

        let c_req = AetherHttpRequest {
            method: c_method.as_ptr(),
            uri: c_uri.as_ptr(),
            headers: if c_headers.is_empty() { std::ptr::null() } else { c_headers.as_ptr() },
            headers_len: c_headers.len(),
            body: std::ptr::null(),
            body_len: 0,
        };

        let mut out = AetherProvidedLayout {
            screen_bytes: std::ptr::null_mut(),
            screen_len: 0,
            cache_key: std::ptr::null_mut(),
            context: std::ptr::null_mut(),
            free_fn: None,
        };

        let ok = unsafe { layout_fn(self.vtable.user_data, c_route.as_ptr(), &c_req, &mut out) };
        if !ok {
            return None;
        }

        let bytes = if out.screen_bytes.is_null() || out.screen_len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(out.screen_bytes, out.screen_len).to_vec() }
        };
        let cache_key = if out.cache_key.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(out.cache_key).to_string_lossy().into_owned() }
        };

        if let Some(free_fn) = out.free_fn {
            unsafe {
                free_fn(out.context, out.screen_bytes, out.screen_len, out.cache_key);
            }
        }

        if bytes.is_empty() {
            return None;
        }
        Some(ProvidedLayout::new(bytes, cache_key))
    }
}

unsafe fn opt_cstr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        None
    } else {
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_new(
    app_root: *const c_char,
    mode: AetherServerMode,
    provider_vtable: *const AetherLayoutProviderVTable,
) -> *mut AetherServer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        clear_last_report();
        let Some(root_str) = opt_cstr(app_root) else {
            set_last_report("app_root pointer is null");
            return std::ptr::null_mut();
        };
        let rust_mode = match mode {
            AetherServerMode::Development => Mode::Development,
            AetherServerMode::Production => Mode::Production,
        };
        let mut builder = Server::builder(root_str).mode(rust_mode);
        if !provider_vtable.is_null() {
            let vtable = *provider_vtable;
            if vtable.layout_fn.is_some() {
                builder = builder.layout_provider(CLayoutProvider { vtable });
            } else if let Some(release_fn) = vtable.release_fn {
                release_fn(vtable.user_data);
            }
        }
        match builder.build() {
            Ok(inner) => Box::into_raw(Box::new(AetherServer { inner })),
            Err(err) => {
                set_last_report(err.to_string());
                std::ptr::null_mut()
            }
        }
    }));

    match result {
        Ok(ptr) => ptr,
        Err(_) => {
            set_last_report("panic in aether_server_new");
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_free(server: *mut AetherServer) {
    if !server.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            drop(Box::from_raw(server));
        }));
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_handle(
    server: *const AetherServer,
    request: *const AetherHttpRequest,
) -> *mut AetherHttpResponse {
    let result = catch_unwind(AssertUnwindSafe(|| {
        clear_last_report();
        if server.is_null() {
            set_last_report("server pointer is null");
            return std::ptr::null_mut();
        }
        if request.is_null() {
            set_last_report("request pointer is null");
            return std::ptr::null_mut();
        }
        let srv = &(*server).inner;
        let req = &*request;
        let method_str = opt_cstr(req.method).unwrap_or_else(|| "GET".to_string());
        let uri_str = opt_cstr(req.uri).unwrap_or_else(|| "/".to_string());

        let mut builder = axum::http::Request::builder().method(method_str.as_str()).uri(&uri_str);
        if !req.headers.is_null() && req.headers_len > 0 {
            let slice = std::slice::from_raw_parts(req.headers, req.headers_len);
            for h in slice {
                if let (Some(k), Some(v)) = (opt_cstr(h.name), opt_cstr(h.value)) {
                    builder = builder.header(k, v);
                }
            }
        }
        let body_vec = if req.body.is_null() || req.body_len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(req.body, req.body_len).to_vec()
        };

        let http_req = match builder.body(body_vec) {
            Ok(r) => r,
            Err(e) => {
                set_last_report(format!("Invalid HTTP request: {e}"));
                return std::ptr::null_mut();
            }
        };

        match srv.handle_sync(http_req) {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let mut raw_headers = Vec::with_capacity(resp.headers().len());
                for (k, v) in resp.headers().iter() {
                    if let Ok(v_str) = v.to_str() {
                        if let (Ok(ck), Ok(cv)) = (CString::new(k.as_str()), CString::new(v_str)) {
                            raw_headers
                                .push(AetherHeader { name: ck.into_raw(), value: cv.into_raw() });
                        }
                    }
                }
                let boxed_headers = raw_headers.into_boxed_slice();
                let headers_len = boxed_headers.len();
                let headers_ptr = if headers_len == 0 {
                    std::ptr::null_mut()
                } else {
                    Box::into_raw(boxed_headers) as *mut AetherHeader
                };

                let boxed_body = resp.into_body().into_boxed_slice();
                let body_len = boxed_body.len();
                let body_ptr = if body_len == 0 {
                    std::ptr::null_mut()
                } else {
                    Box::into_raw(boxed_body) as *mut u8
                };

                Box::into_raw(Box::new(AetherHttpResponse {
                    status,
                    headers: headers_ptr,
                    headers_len,
                    body: body_ptr,
                    body_len,
                }))
            }
            Err(err) => {
                set_last_report(err.to_string());
                std::ptr::null_mut()
            }
        }
    }));

    match result {
        Ok(ptr) => ptr,
        Err(_) => {
            set_last_report("panic in aether_server_handle");
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_response_free(response: *mut AetherHttpResponse) {
    if !response.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let resp = Box::from_raw(response);
            if !resp.headers.is_null() && resp.headers_len > 0 {
                let slice_ptr = std::ptr::slice_from_raw_parts_mut(resp.headers, resp.headers_len);
                let boxed_headers = Box::from_raw(slice_ptr);
                for h in boxed_headers.iter() {
                    if !h.name.is_null() {
                        drop(CString::from_raw(h.name as *mut c_char));
                    }
                    if !h.value.is_null() {
                        drop(CString::from_raw(h.value as *mut c_char));
                    }
                }
            }
            if !resp.body.is_null() && resp.body_len > 0 {
                let body_slice = std::ptr::slice_from_raw_parts_mut(resp.body, resp.body_len);
                drop(Box::from_raw(body_slice));
            }
        }));
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_publish(
    server: *const AetherServer,
    channel: *const c_char,
    payload: *const u8,
    payload_len: usize,
) -> isize {
    let result = catch_unwind(AssertUnwindSafe(|| {
        clear_last_report();
        if server.is_null() {
            set_last_report("server pointer is null");
            return -1isize;
        }
        let Some(channel_str) = opt_cstr(channel) else {
            set_last_report("channel is null or empty");
            return -1isize;
        };
        let payload_slice = if payload.is_null() || payload_len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(payload, payload_len)
        };
        match (*server).inner.publish(&channel_str, payload_slice) {
            Ok(count) => count as isize,
            Err(err) => {
                set_last_report(err.to_string());
                -1isize
            }
        }
    }));

    match result {
        Ok(code) => code,
        Err(_) => {
            set_last_report("panic in aether_server_publish");
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_web_patches(
    server: *const AetherServer,
    route: *const c_char,
    tree_patches_ptr: *const u8,
    tree_patches_len: usize,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(not(feature = "bazel"))]
        use aether_web_ssr::ProtoParse as _;
        #[cfg(feature = "bazel")]
        use protobuf::Parse as _;

        clear_last_report();
        if server.is_null() {
            set_last_report("server pointer is null");
            return std::ptr::null_mut();
        }
        let Some(route_str) = opt_cstr(route) else {
            set_last_report("route pointer is null");
            return std::ptr::null_mut();
        };
        let bytes = if tree_patches_ptr.is_null() || tree_patches_len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(tree_patches_ptr, tree_patches_len)
        };
        let stripped = aether_web_ssr::strip_magic_bytes(bytes);
        let Ok(patches) = layout_rust_proto::TreePatches::parse(stripped) else {
            set_last_report("Failed to parse TreePatches protobuf");
            return std::ptr::null_mut();
        };
        let srv = &(*server).inner;
        match srv.web_patches_json(&route_str, &patches) {
            Ok(json_val) => {
                let s = serde_json::to_string(&json_val).unwrap_or_else(|_| "{}".to_string());
                CString::new(s).unwrap_or_default().into_raw()
            }
            Err(err) => {
                set_last_report(err.to_string());
                std::ptr::null_mut()
            }
        }
    }));

    match result {
        Ok(ptr) => ptr,
        Err(_) => {
            set_last_report("panic in aether_server_web_patches");
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_last_report() -> *mut c_char {
    LAST_SERVER_REPORT.with(|cell| {
        let s = cell.borrow();
        CString::new(s.as_str()).unwrap_or_default().into_raw()
    })
}

#[no_mangle]
pub unsafe extern "C" fn aether_server_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            drop(CString::from_raw(ptr));
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn test_layout_callback(
        user_data: *mut c_void,
        route: *const c_char,
        _request: *const AetherHttpRequest,
        out_layout: *mut AetherProvidedLayout,
    ) -> bool {
        #[cfg(not(feature = "bazel"))]
        use aether_web_ssr::ProtoSerialize as _;
        #[cfg(feature = "bazel")]
        use protobuf::Serialize as _;

        let route_str = CStr::from_ptr(route).to_string_lossy();
        if route_str != "/c_abi_route" {
            return false;
        }
        let tag = *(user_data as *const u32);
        let a2ui = format!(
            r#"[
                {{"version":"v1.0","createSurface":{{"surfaceId":"main","catalogId":"standard"}}}},
                {{"version":"v1.0","updateComponents":{{"surfaceId":"main","components":[
                    {{"id":"root","component":"Text","text":"C ABI Tag {tag}"}}
                ]}}}}
            ]"#
        );
        let mut sink = aether_common::DiagnosticSink::new();
        let Some(screen) = aether_a2ui_compiler::compile(
            &a2ui,
            &aether_a2ui_compiler::CompileOptions {
                file: "c_abi.a2ui.json",
                route: "/c_abi_route",
                action_url: None,
                ..aether_a2ui_compiler::CompileOptions::default()
            },
            &mut sink,
        ) else {
            return false;
        };
        let Ok(bytes) = screen.serialize().map(|b| b.to_vec()) else {
            return false;
        };
        let boxed = bytes.into_boxed_slice();
        let len = boxed.len();
        let ptr = Box::into_raw(boxed) as *mut u8;
        let key = CString::new(format!("c_abi_{tag}")).unwrap().into_raw();

        unsafe extern "C" fn free_layout(
            _ctx: *mut c_void,
            screen_bytes: *mut u8,
            screen_len: usize,
            cache_key: *mut c_char,
        ) {
            if !screen_bytes.is_null() && screen_len > 0 {
                drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(screen_bytes, screen_len)));
            }
            if !cache_key.is_null() {
                drop(CString::from_raw(cache_key));
            }
        }

        (*out_layout).screen_bytes = ptr;
        (*out_layout).screen_len = len;
        (*out_layout).cache_key = key;
        (*out_layout).context = std::ptr::null_mut();
        (*out_layout).free_fn = Some(free_layout);
        true
    }

    #[test]
    fn test_c_abi_server_handle_and_layout_provider() {
        let _globals = crate::SERVER_GLOBALS_TEST_LOCK.blocking_lock();
        let tmp = std::env::temp_dir().join(format!(
            "aether_server_ffi_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(
            tmp.join("aether_app_config.json"),
            r#"{"app":{"name":"FFIApp","version":"1.0.0"}}"#,
        )
        .unwrap();

        let prev_cfg = crate::config::get_cached_app_config();
        let root_c = CString::new(tmp.to_string_lossy().as_ref()).unwrap();
        let tag: u32 = 42;
        let vtable = AetherLayoutProviderVTable {
            user_data: (&tag as *const u32) as *mut c_void,
            layout_fn: Some(test_layout_callback),
            release_fn: None,
        };

        unsafe {
            let srv = aether_server_new(root_c.as_ptr(), AetherServerMode::Development, &vtable);
            assert!(!srv.is_null());

            let method = CString::new("GET").unwrap();
            let uri = CString::new("/c_abi_route").unwrap();
            let req = AetherHttpRequest {
                method: method.as_ptr(),
                uri: uri.as_ptr(),
                headers: std::ptr::null(),
                headers_len: 0,
                body: std::ptr::null(),
                body_len: 0,
            };

            let resp = aether_server_handle(srv, &req);
            assert!(!resp.is_null());
            assert_eq!((*resp).status, 200);
            let body = std::slice::from_raw_parts((*resp).body, (*resp).body_len);
            let html = String::from_utf8_lossy(body);
            assert!(html.contains("C ABI Tag 42"), "expected rendered provider text: {html}");

            let ch = CString::new("a2ui/session-1").unwrap();
            let payload = br#"{"dynamic_state":{"step":"confirm"}}"#;
            let published =
                aether_server_publish(srv, ch.as_ptr(), payload.as_ptr(), payload.len());
            assert!(published >= 0, "expected non-negative publish count, got {published}");

            aether_server_response_free(resp);

            // Verify aether_server_web_patches and route script registration
            #[cfg(not(feature = "bazel"))]
            use aether_web_ssr::ProtoSerialize as _;
            #[cfg(feature = "bazel")]
            use protobuf::Serialize as _;

            let mut patches = layout_rust_proto::TreePatches::new();
            let mut btn = layout_rust_proto::UINode::new();
            btn.set_id("ffi_patch_btn");
            btn.set_type(layout_rust_proto::NodeType::Button);
            btn.set_text_value("Confirm");
            let mut cmd = layout_rust_proto::Command::new();
            cmd.set_type(layout_rust_proto::CommandType::SetState);
            let mut ss = layout_rust_proto::SetStateParams::new();
            ss.set_key("confirmed");
            let mut val = aether_web_ssr::expr_rust_proto::Expr::new();
            let mut c = aether_web_ssr::expr_rust_proto::Constant::new();
            c.set_bool_value(true);
            val.set_const_expr(c);
            ss.set_value_expr(val);
            cmd.set_set_state_params(ss);
            let mut act = layout_rust_proto::Action::new();
            act.set_trigger("onClick");
            act.commands_mut().push(cmd);
            btn.actions_mut().push(act);
            let mut ins = layout_rust_proto::InsertNode::new();
            ins.set_parent_id("root");
            ins.set_index(0);
            ins.set_node(btn);
            let mut tp = layout_rust_proto::TreePatch::new();
            tp.set_insert(ins);
            patches.patches_mut().push(tp);
            let patches_bytes = patches.serialize().unwrap();

            let route_c = CString::new("/c_abi_route").unwrap();
            let json_ptr = aether_server_web_patches(
                srv,
                route_c.as_ptr(),
                patches_bytes.as_ptr(),
                patches_bytes.len(),
            );
            assert!(!json_ptr.is_null());
            let json_str = CStr::from_ptr(json_ptr).to_string_lossy().into_owned();
            aether_server_free_string(json_ptr);

            let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            assert_eq!(parsed["patches"][0]["op"].as_str(), Some("insert"));
            assert_eq!(parsed["patches"][0]["target_id"].as_str(), Some("root"));
            let script_url = parsed["script_url"].as_str().expect("expected script_url");

            // Fetch the registered patch script URL via aether_server_handle
            let script_uri = CString::new(script_url).unwrap();
            let script_req = AetherHttpRequest {
                method: method.as_ptr(),
                uri: script_uri.as_ptr(),
                headers: std::ptr::null(),
                headers_len: 0,
                body: std::ptr::null(),
                body_len: 0,
            };
            let script_resp = aether_server_handle(srv, &script_req);
            assert!(!script_resp.is_null());
            assert_eq!((*script_resp).status, 200);
            let script_body =
                std::slice::from_raw_parts((*script_resp).body, (*script_resp).body_len);
            let script_js = String::from_utf8_lossy(script_body);
            assert!(
                script_js.contains("Object.assign(window.__ae_expr_manifest"),
                "expected registered patch manifest JS: {script_js}"
            );
            aether_server_response_free(script_resp);

            aether_server_free(srv);
        }

        if let Ok(mut guard) = crate::config::APP_CONFIG_CACHE.write() {
            *guard = Some(prev_cfg);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
