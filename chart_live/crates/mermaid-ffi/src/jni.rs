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

//! JNI entry points for `com.google.chartlive.mermaid.MermaidLiveNative`:
//!
//! ```kotlin
//! object MermaidLiveNative {
//!     external fun render(code: String, flags: Int, output: Int): ByteArray?
//!     external fun renderBundle(code: String, flags: Int): ByteArray?
//! }
//! ```
//!
//! `render` returns one output (`MERMAID_LIVE_OUTPUT_*`); `renderBundle` returns what a
//! canvas needs in one call: `[CL2D length: u32 LE][CL2D][report JSON]`. Both return null
//! and throw `RuntimeException` on an internal error, never crashing the app.

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jint;
use jni::EnvUnowned;

use crate::{render_bytes, OUTPUT_CL2D, OUTPUT_REPORT_JSON};

fn with_code<'local>(
    mut env: EnvUnowned<'local>,
    code: JString<'local>,
    make: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JByteArray<'_>> {
        let code = code.try_to_string(env)?;
        match make(code.as_bytes()) {
            Some(bytes) => env.byte_array_from_slice(&bytes),
            None => Ok(JByteArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `MermaidLiveNative.render(code, flags, output)`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_mermaid_MermaidLiveNative_render<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: JString<'local>,
    flags: jint,
    output: jint,
) -> JByteArray<'local> {
    with_code(env, code, |code| {
        let result = render_bytes(code, flags as u32);
        result.data(output as u32).map(<[u8]>::to_vec)
    })
}

/// `MermaidLiveFfi.render(code, flags, output)` for minimal JNI hosts that link only the FFI
/// without the `mermaid-live-android` Kotlin runtime classes.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_mermaid_MermaidLiveFfi_render<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: JString<'local>,
    flags: jint,
    output: jint,
) -> JByteArray<'local> {
    with_code(env, code, |code| {
        let result = render_bytes(code, flags as u32);
        result.data(output as u32).map(<[u8]>::to_vec)
    })
}

/// `MermaidLiveNative.renderBundle(code, flags)`: `[CL2D length][CL2D][report JSON]`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_mermaid_MermaidLiveNative_renderBundle<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: JString<'local>,
    flags: jint,
) -> JByteArray<'local> {
    with_code(env, code, |code| {
        let result = render_bytes(code, flags as u32);
        Some(bundle(result.data(OUTPUT_CL2D)?, result.data(OUTPUT_REPORT_JSON)?))
    })
}

/// `[cl2d length: u32 LE][cl2d][json]`.
pub(crate) fn bundle(cl2d: &[u8], json: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + cl2d.len() + json.len());
    out.extend_from_slice(&(cl2d.len() as u32).to_le_bytes());
    out.extend_from_slice(cl2d);
    out.extend_from_slice(json);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_is_length_prefixed_cl2d_then_json() {
        let b = bundle(b"CL2Dxx", b"{}");
        assert_eq!(&b[..4], &6u32.to_le_bytes());
        assert_eq!(&b[4..10], b"CL2Dxx");
        assert_eq!(&b[10..], b"{}");
    }
}
