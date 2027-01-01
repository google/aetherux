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

//! Shared bridge over `three-live-sim-core` used by Boa, QuickJS, and Swift's JavaScriptCore host.

use std::ffi::CString;
use std::os::raw::c_char;
use std::slice;
use three_live_sim::api::*;

pub const BUSY_GAME_JS: &str = include_str!("../../../busy_game.js");
pub const GAME_RUNTIME_JS: &str = include_str!("../../../../js/game_runtime.js");

const MAX_POSE_SLOTS: usize = 512;
const POSE_FLOATS: usize = 12;
const MAX_COMMANDS: usize = 256;
const COMMAND_STRIDE: usize = 8;
const EVENT_STRIDE: usize = 8;
const HEADER_LEN: usize = 32;
const ENTITY_STRIDE: usize = 12;

pub fn create(json: &str) -> i64 {
    // SAFETY: `json` is a valid UTF-8 slice for the duration of the call.
    unsafe { three_live_sim_create(json.as_ptr(), json.len(), std::ptr::null_mut(), 0) }
}

pub fn advance(handle: i64, dt: f64, most: u32) -> i32 {
    three_live_sim_advance(handle, dt, most)
}

pub fn tick_compact(handle: i64, req: &[f64]) -> Vec<f64> {
    let len = three_live_sim_buffer_len(handle).max(0) as usize;
    if len == 0 || req.len() < 4 {
        return Vec::new();
    }
    let mut data = vec![0.0f64; len];
    data[..4].copy_from_slice(&req[..4]);
    let cmd_area = len.saturating_sub(MAX_COMMANDS * COMMAND_STRIDE);
    let cmds = req.len() - 4;
    if cmds > 0 && cmd_area + cmds <= len {
        data[cmd_area..cmd_area + cmds].copy_from_slice(&req[4..]);
    }
    // SAFETY: `data` has exact length `three_live_sim_buffer_len(handle)`.
    unsafe {
        three_live_sim_tick(handle, data.as_mut_ptr(), len);
    }
    let entity_end = (HEADER_LEN + data[17] as usize * ENTITY_STRIDE).min(len);
    let event_area = cmd_area.saturating_sub(MAX_COMMANDS * EVENT_STRIDE);
    let event_len = (data[18] as usize * EVENT_STRIDE).min(cmd_area.saturating_sub(event_area));
    let mut out = Vec::with_capacity(entity_end + event_len);
    out.extend_from_slice(&data[..entity_end]);
    out.extend_from_slice(&data[event_area..event_area + event_len]);
    out
}

pub fn poses(handle: i64) -> Vec<f32> {
    let mut out = vec![0.0f32; MAX_POSE_SLOTS * POSE_FLOATS];
    // SAFETY: `out` is writable for `out.len()` floats.
    let slots = unsafe { three_live_sim_pose(handle, out.as_mut_ptr(), out.len()) };
    if slots <= 0 {
        out.clear();
    } else {
        out.truncate((slots as usize * POSE_FLOATS).min(out.len()));
    }
    out
}

pub fn pack_frame(handle: i64, camera7: &[f64], text: &[u8]) -> Vec<u8> {
    let pose_data = poses(handle);
    let header_bytes = 12;
    let cam_bytes = 7 * 4;
    let pose_bytes = pose_data.len() * 4;
    let mut out = Vec::with_capacity(header_bytes + cam_bytes + pose_bytes + text.len());
    out.extend_from_slice(&1u32.to_ne_bytes());
    out.extend_from_slice(&(text.len() as u32).to_ne_bytes());
    out.extend_from_slice(&(pose_data.len() as u32).to_ne_bytes());
    for i in 0..7 {
        let v = camera7.get(i).copied().unwrap_or(0.0) as f32;
        out.extend_from_slice(&v.to_ne_bytes());
    }
    for f in &pose_data {
        out.extend_from_slice(&f.to_ne_bytes());
    }
    out.extend_from_slice(text);
    out
}

pub fn control(handle: i64, action: i32) -> i32 {
    match action {
        0 => {
            let len = three_live_sim_buffer_len(handle).max(0) as usize;
            let mut data = vec![0.0f64; len];
            // SAFETY: `data` matches `buffer_len`.
            unsafe { three_live_sim_reset(handle, data.as_mut_ptr(), len) }
        }
        3 => three_live_sim_dispose(handle),
        _ => 0,
    }
}

pub fn random_batch(handle: i64, count: usize) -> Vec<f64> {
    (0..count).map(|_| three_live_sim_random(handle)).collect()
}

pub fn math(function_id: u32, a: f64, b: f64) -> f64 {
    three_live_sim_math(function_id, a, b)
}

pub fn inspect(handle: i64, request: &str) -> String {
    let mut out = vec![0u8; 1 << 16];
    // SAFETY: both buffers are valid for their lengths.
    let n = unsafe {
        three_live_sim_inspect(
            handle,
            request.as_ptr(),
            request.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    };
    if n <= 0 {
        "{}".to_string()
    } else {
        String::from_utf8_lossy(&out[..(n as usize).min(out.len())]).into_owned()
    }
}

// ---- C ABI exports for Swift JavaScriptCore host ----

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_create(json_utf8: *const c_char, len: usize) -> i64 {
    if json_utf8.is_null() {
        return -1;
    }
    let bytes = slice::from_raw_parts(json_utf8 as *const u8, len);
    match std::str::from_utf8(bytes) {
        Ok(s) => create(s),
        Err(_) => -1,
    }
}

#[no_mangle]
pub extern "C" fn gpb_sim_advance(handle: i64, dt: f64, most: u32) -> i32 {
    advance(handle, dt, most)
}

#[no_mangle]
pub extern "C" fn gpb_sim_buffer_len(handle: i64) -> i32 {
    three_live_sim_buffer_len(handle)
}

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_tick_compact(
    handle: i64,
    req: *const f64,
    req_len: usize,
    out: *mut f64,
    out_cap: usize,
) -> i32 {
    if req.is_null() || out.is_null() {
        return -1;
    }
    let compact = tick_compact(handle, slice::from_raw_parts(req, req_len));
    if compact.len() > out_cap {
        return -(compact.len() as i32);
    }
    std::ptr::copy_nonoverlapping(compact.as_ptr(), out, compact.len());
    compact.len() as i32
}

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_pose_floats(handle: i64, out: *mut f32, out_cap: usize) -> i32 {
    if out.is_null() {
        return -1;
    }
    let p = poses(handle);
    if p.len() > out_cap {
        return -(p.len() as i32);
    }
    std::ptr::copy_nonoverlapping(p.as_ptr(), out, p.len());
    p.len() as i32
}

#[no_mangle]
pub extern "C" fn gpb_sim_control(handle: i64, action: i32) -> i32 {
    control(handle, action)
}

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_random_batch(handle: i64, out: *mut f64, count: usize) {
    if out.is_null() || count == 0 {
        return;
    }
    let dst = slice::from_raw_parts_mut(out, count);
    for slot in dst {
        *slot = three_live_sim_random(handle);
    }
}

#[no_mangle]
pub extern "C" fn gpb_sim_math(function_id: u32, a: f64, b: f64) -> f64 {
    math(function_id, a, b)
}

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_pack_frame(
    handle: i64,
    camera7: *const f64,
    text: *const u8,
    text_len: usize,
    out: *mut u8,
    out_cap: usize,
) -> i32 {
    if camera7.is_null() || out.is_null() {
        return -1;
    }
    let cam = slice::from_raw_parts(camera7, 7);
    let txt = if text.is_null() || text_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(text, text_len)
    };
    let packed = pack_frame(handle, cam, txt);
    if packed.len() > out_cap {
        return -(packed.len() as i32);
    }
    std::ptr::copy_nonoverlapping(packed.as_ptr(), out, packed.len());
    packed.len() as i32
}

#[no_mangle]
pub unsafe extern "C" fn gpb_sim_inspect_alloc(
    handle: i64,
    req_utf8: *const c_char,
    req_len: usize,
) -> *mut c_char {
    let req = if req_utf8.is_null() {
        ""
    } else {
        std::str::from_utf8(slice::from_raw_parts(req_utf8 as *const u8, req_len)).unwrap_or("")
    };
    let s = inspect(handle, req);
    CString::new(s).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}
