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

//! JNI entry points for `com.google.chartlive.d3.D3LiveNative`.

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jint;
use jni::EnvUnowned;

use crate::{
    dispatch_with_thread_engine, render_with_thread_engine, OUTPUT_CL2D, OUTPUT_REPORT_JSON,
};

/// Encodes `[cl2d length: u32 LE][cl2d][report JSON]`.
pub(crate) fn bundle(cl2d: &[u8], json: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + cl2d.len() + json.len());
    out.extend_from_slice(&(cl2d.len() as u32).to_le_bytes());
    out.extend_from_slice(cl2d);
    out.extend_from_slice(json);
    out
}

/// `D3LiveNative.render(code, dataJson, width, height, flags, output)`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_d3_D3LiveNative_render<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: JString<'local>,
    data_json: JString<'local>,
    width: jint,
    height: jint,
    flags: jint,
    output: jint,
) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JByteArray<'_>> {
        let code_str = code.try_to_string(env)?;
        let data_str =
            if data_json.is_null() { String::new() } else { data_json.try_to_string(env)? };
        let res = render_with_thread_engine(
            code_str.as_bytes(),
            data_str.as_bytes(),
            width.max(0) as u32,
            height.max(0) as u32,
            flags as u32,
        );
        match res.data(output as u32) {
            Some(bytes) => env.byte_array_from_slice(bytes),
            None => Ok(JByteArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `D3LiveNative.renderBundle(code, dataJson, width, height, flags)`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_d3_D3LiveNative_renderBundle<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: JString<'local>,
    data_json: JString<'local>,
    width: jint,
    height: jint,
    flags: jint,
) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JByteArray<'_>> {
        let code_str = code.try_to_string(env)?;
        let data_str =
            if data_json.is_null() { String::new() } else { data_json.try_to_string(env)? };
        let res = render_with_thread_engine(
            code_str.as_bytes(),
            data_str.as_bytes(),
            width.max(0) as u32,
            height.max(0) as u32,
            flags as u32,
        );
        let Some(cl2d) = res.data(OUTPUT_CL2D) else {
            return Ok(JByteArray::null());
        };
        let Some(json) = res.data(OUTPUT_REPORT_JSON) else {
            return Ok(JByteArray::null());
        };
        env.byte_array_from_slice(&bundle(cl2d, json))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `D3LiveNative.dispatchBundle(sceneId, eventJson)`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_d3_D3LiveNative_dispatchBundle<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    scene_id: JString<'local>,
    event_json: JString<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JByteArray<'_>> {
        let sid = scene_id.try_to_string(env)?;
        let ev = event_json.try_to_string(env)?;
        let res = dispatch_with_thread_engine(sid.as_bytes(), ev.as_bytes());
        let Some(cl2d) = res.data(OUTPUT_CL2D) else {
            return Ok(JByteArray::null());
        };
        let Some(json) = res.data(OUTPUT_REPORT_JSON) else {
            return Ok(JByteArray::null());
        };
        env.byte_array_from_slice(&bundle(cl2d, json))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_encodes_little_endian_length_prefix() {
        let b = bundle(b"CL2D!!", b"{\"ok\":true}");
        assert_eq!(&b[..4], &6u32.to_le_bytes());
        assert_eq!(&b[4..10], b"CL2D!!");
        assert_eq!(&b[10..], b"{\"ok\":true}");
    }
}

/// `D3LiveNative.aiCall(requestJson)`: see `d3_live_ai_call`.
#[no_mangle]
pub extern "system" fn Java_com_google_chartlive_d3_D3LiveNative_aiCall<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    request: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'_>> {
        let req = request.try_to_string(env)?;
        env.new_string(chart_live_ai::ffi_call(&req))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
