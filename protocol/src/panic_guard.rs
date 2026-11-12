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

use std::panic::{catch_unwind, AssertUnwindSafe};
use crate::status::{AetherStatus, AetherStatusCode, set_last_status};

#[inline]
pub fn catch_ffi_boundary<F, T>(default_err_val: T, op: F) -> T
where
    F: FnOnce() -> Result<T, AetherStatus>,
{
    match catch_unwind(AssertUnwindSafe(op)) {
        Ok(Ok(val)) => val,
        Ok(Err(status)) => {
            set_last_status(status);
            default_err_val
        }
        Err(panic_payload) => {
            let panic_msg = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                *s
            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                s.as_str()
            } else {
                "Aether: unknown Rust panic occurred"
            };

            let status = AetherStatus::new(
                AetherStatusCode::Internal,
                format!("Rust Panic Trapped: {}", panic_msg),
            );
            set_last_status(status);
            default_err_val
        }
    }
}
