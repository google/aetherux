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

use std::cell::RefCell;
use std::ffi::CString;
use std::os::raw::c_char;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AetherStatusCode {
    Ok = 0,
    Cancelled = 1,
    Unknown = 2,
    InvalidArgument = 3,
    DeadlineExceeded = 4,
    NotFound = 5,
    AlreadyExists = 6,
    PermissionDenied = 7,
    ResourceExhausted = 8,
    FailedPrecondition = 9,
    Aborted = 10,
    OutOfRange = 11,
    Unimplemented = 12,
    Internal = 13,
    Unavailable = 14,
    DataLoss = 15,
}

#[repr(C)]
pub struct AetherStatus {
    pub code: AetherStatusCode,
    pub message: *const c_char,
    pub message_len: usize,
    pub free_fn: Option<unsafe extern "C" fn(*const c_char, usize)>,
}

unsafe extern "C" fn free_status_string(ptr: *const c_char, _len: usize) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr as *mut c_char);
    }
}

impl AetherStatus {
    pub fn ok() -> Self {
        Self {
            code: AetherStatusCode::Ok,
            message: std::ptr::null(),
            message_len: 0,
            free_fn: None,
        }
    }

    pub fn new(code: AetherStatusCode, msg: impl Into<String>) -> Self {
        let s = msg.into();
        let len = s.len();
        match CString::new(s) {
            Ok(c_str) => Self {
                code,
                message: c_str.into_raw(),
                message_len: len,
                free_fn: Some(free_status_string),
            },
            Err(_) => Self {
                code,
                message: b"Internal string conversion error\0".as_ptr() as *const c_char,
                message_len: 32,
                free_fn: None,
            },
        }
    }
}

thread_local! {
    static LAST_STATUS: RefCell<AetherStatus> = RefCell::new(AetherStatus::ok());
}

pub fn set_last_status(status: AetherStatus) {
    LAST_STATUS.with(|cell| {
        *cell.borrow_mut() = status;
    });
}

pub fn take_last_status() -> AetherStatus {
    LAST_STATUS.with(|cell| {
        let mut status = cell.borrow_mut();
        std::mem::replace(&mut *status, AetherStatus::ok())
    })
}
