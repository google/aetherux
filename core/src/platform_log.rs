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

//! Diagnostics that survive the platform they run on.
//!
//! `eprintln!` writes to stderr, and on Android stderr is `/dev/null` unless
//! the process happened to be started from a shell. Every diagnostic this
//! crate emitted used to be invisible in production for exactly that reason,
//! which is the worst of both worlds: the cost of formatting the message is
//! paid and nobody can read the result.
//!
//! This module routes diagnostics through `__android_log_write` on device and
//! keeps stdout/stderr everywhere else, where it is what host, Robolectric and
//! `cargo test` harnesses capture.
//!
//! It deliberately lives outside `jni_bridge`, which is `#[cfg(jni)]`. The core
//! is shared with iOS and the web, but it is also *linked into the Android
//! `.so`* — so a diagnostic in `lib.rs` or `boa_runtime.rs` is just as invisible
//! on device as one in the bridge was. Gating on `target_os = "android"` rather
//! than on `jni` is what makes that work.

/// Android log priority levels, matching `<android/log.h>`.
#[cfg(target_os = "android")]
mod log_priority {
    pub const INFO: std::os::raw::c_int = 4;
    pub const ERROR: std::os::raw::c_int = 6;
}

#[cfg(target_os = "android")]
extern "C" {
    fn __android_log_write(
        prio: std::os::raw::c_int,
        tag: *const std::os::raw::c_char,
        text: *const std::os::raw::c_char,
    ) -> std::os::raw::c_int;
}

/// Writes a diagnostic where it can actually be read.
///
/// `is_error` picks the logcat priority; on non-Android it picks stdout vs
/// stderr. Interior NULs make a message undeliverable to logcat, in which case
/// it is dropped rather than truncated at the NUL -- a silently truncated
/// diagnostic is worse than an absent one.
pub fn aether_log(is_error: bool, message: &str) {
    #[cfg(target_os = "android")]
    {
        if let (Ok(tag), Ok(msg)) =
            (std::ffi::CString::new("Aether"), std::ffi::CString::new(message))
        {
            let prio = if is_error { log_priority::ERROR } else { log_priority::INFO };
            unsafe {
                __android_log_write(prio, tag.as_ptr(), msg.as_ptr());
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        if is_error {
            eprintln!("{}", message);
        } else {
            println!("{}", message);
        }
    }
}

/// Logs an error diagnostic. `format!`-style.
///
/// Exported at the crate root by `#[macro_use]`, so call it unqualified.
#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => { $crate::platform_log::aether_log(true, &format!($($arg)*)) };
}

/// Logs an informational diagnostic. `format!`-style.
///
/// Note this is *unconditional*: unlike the Kotlin `Log.v`, there is no
/// verbosity gate, so the `format!` runs and allocates on every call. Do not
/// put one of these on a per-node or per-frame path.
#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => { $crate::platform_log::aether_log(false, &format!($($arg)*)) };
}
