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

//! Native kernel extensions: C-ABI functions a package's native library
//! exposes to its script module, bound as globals in the module's realm.
//!
//! The ABI (version 1) is layout-compatible with three-live's
//! `three_live_kernels.h`: a static table of descriptors, each naming a JS
//! global, a signature and one generic `invoke(scalars, slices) -> buffer`
//! entry point, plus a library function that frees returned buffers. The
//! binder knows the signature grammar, not any kernel: a package library with
//! no Boa in it accelerates its module through Aether's single Boa.
//!
//! Signature grammar: `(<input>,...)-><output>`.
//! Inputs: `f` number; `b` typed array or `ArrayBuffer` bytes; `u32s` index
//! array as `u32` bytes; `i` index array bytes plus `1` (u16) or `0` (u32) as
//! a scalar; `s` UTF-8 string; `a` number array as native `f64`s; `z` entry
//! list `[{filename, data}]` packed as `[count:u32][name_len:u32 name
//! data_len:u32 data]*`.
//! Outputs: `geom` `{positions, normals, uvs, indices}`; `f32`; `idx`
//! (`Uint16Array` or `Uint32Array`); `u8`; `u8?`; `str`; `u32`; `maps3?`;
//! `maps2?`; `pnguri?`; `pngrgba?` (see `three_live_kernels.h`).

use std::ffi::{c_char, c_void, CStr};
use std::sync::Mutex;

use boa_engine::builtins::typed_array::TypedArrayKind;
use boa_engine::object::builtins::{
    AlignedVec, JsArray, JsArrayBuffer, JsFloat32Array, JsTypedArray, JsUint16Array, JsUint32Array,
    JsUint8Array,
};
use boa_engine::{
    js_string, Context, JsNativeError, JsObject, JsResult, JsString, JsValue, NativeFunction,
};

use crate::LockRecover;

/// The kernel ABI version this binder implements.
pub const KERNEL_ABI_VERSION: u32 = 1;
const _: () = assert!(KERNEL_ABI_VERSION == crate::script_modules::KERNEL_ABI_VERSION);

/// Most descriptors one table may hold.
const MAX_KERNELS_PER_TABLE: usize = 256;
/// Status of a successful call.
const KERNEL_OK: u32 = 0;
/// Status of a call that exceeded the library's quota.
const KERNEL_ERR_QUOTA_EXCEEDED: u32 = 2;

/// A borrowed byte slice passed to a kernel.
#[repr(C)]
pub struct KernelSlice {
    pub data: *const u8,
    pub len: usize,
}

/// A buffer a kernel returns; freed with the table's free function.
#[repr(C)]
pub struct KernelBuffer {
    pub data: *mut u8,
    pub len: usize,
    pub capacity: usize,
    pub status: u32,
}

/// The generic entry point of every kernel.
pub type KernelInvokeFn = unsafe extern "C" fn(
    scalars: *const f64,
    scalar_count: usize,
    slices: *const KernelSlice,
    slice_count: usize,
) -> KernelBuffer;

/// Frees a buffer a kernel returned.
pub type KernelFreeFn = unsafe extern "C" fn(data: *mut u8, capacity: usize);

/// One table entry (`ThreeLiveKernelDescriptor`).
#[repr(C)]
pub struct KernelDescriptor {
    pub kernel_id: u32,
    pub name: *const c_char,
    pub js_global_name: *const c_char,
    pub signature: *const c_char,
    pub fn_ptr: *const c_void,
    pub invoke: KernelInvokeFn,
}

/// A kernel, copied out of a registered table.
#[derive(Clone)]
struct Kernel {
    js_global_name: String,
    inputs: Vec<Input>,
    output: Output,
    invoke: KernelInvokeFn,
    free: KernelFreeFn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Number,
    Bytes,
    U32Indices,
    Indices,
    Utf8,
    NumberArray,
    EntryList,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Output {
    Geometry,
    F32,
    Indices,
    U8,
    U8OrNull,
    Utf8,
    U32,
    Maps3OrNull,
    Maps2OrNull,
    PngUriOrNull,
    PngRgbaOrNull,
}

fn parse_input(token: &str) -> Option<Input> {
    Some(match token {
        "f" => Input::Number,
        "b" => Input::Bytes,
        "u32s" => Input::U32Indices,
        "i" => Input::Indices,
        "s" => Input::Utf8,
        "a" => Input::NumberArray,
        "z" => Input::EntryList,
        _ => return None,
    })
}

fn parse_output(token: &str) -> Option<Output> {
    Some(match token {
        "geom" => Output::Geometry,
        "f32" => Output::F32,
        "idx" => Output::Indices,
        "u8" => Output::U8,
        "u8?" => Output::U8OrNull,
        "str" => Output::Utf8,
        "u32" => Output::U32,
        "maps3?" => Output::Maps3OrNull,
        "maps2?" => Output::Maps2OrNull,
        "pnguri?" => Output::PngUriOrNull,
        "pngrgba?" => Output::PngRgbaOrNull,
        _ => return None,
    })
}

/// Parses `(<inputs>)-><output>`.
fn parse_signature(signature: &str) -> Option<(Vec<Input>, Output)> {
    let (inputs, output) = signature.strip_prefix('(')?.split_once(")->")?;
    let inputs =
        inputs.split(',').filter(|t| !t.is_empty()).map(parse_input).collect::<Option<Vec<_>>>()?;
    Some((inputs, parse_output(output)?))
}

/// Registered tables, by extension name.
static EXTENSIONS: Mutex<Vec<(String, Vec<Kernel>)>> = Mutex::new(Vec::new());

/// Registers the kernel table `table` (`count` descriptors) under `extension`,
/// replacing an earlier registration of the same name.
///
/// # Safety
///
/// `table` must point to `count` descriptors that, together with the strings
/// they point to, `free` and the functions they name, stay valid for the life
/// of the process (a static table in a library that is never unloaded).
pub unsafe fn register_table(
    extension: &str,
    table: *const KernelDescriptor,
    count: usize,
    abi_version: u32,
    free: KernelFreeFn,
) -> Result<usize, String> {
    if abi_version != KERNEL_ABI_VERSION {
        return Err(format!(
            "kernel extension {extension:?} has ABI version {abi_version}; Aether supports {KERNEL_ABI_VERSION}"
        ));
    }
    if table.is_null() || count == 0 || count > MAX_KERNELS_PER_TABLE {
        return Err(format!("kernel extension {extension:?}: invalid table ({count} entries)"));
    }
    // SAFETY: the caller guarantees `count` valid descriptors at `table`.
    let descriptors = unsafe { std::slice::from_raw_parts(table, count) };
    let mut kernels = Vec::with_capacity(count);
    for d in descriptors {
        let text = |p: *const c_char| -> Option<String> {
            if p.is_null() {
                return None;
            }
            // SAFETY: non-null descriptor strings are NUL-terminated statics.
            unsafe { CStr::from_ptr(p) }.to_str().ok().map(str::to_string)
        };
        let (Some(js_global_name), Some(signature)) = (text(d.js_global_name), text(d.signature))
        else {
            return Err(format!("kernel extension {extension:?}: descriptor without a name"));
        };
        if !is_identifier(&js_global_name) {
            return Err(format!("kernel extension {extension:?}: bad global {js_global_name:?}"));
        }
        let Some((inputs, output)) = parse_signature(&signature) else {
            return Err(format!(
                "kernel extension {extension:?}: unsupported signature {signature:?} for {js_global_name}"
            ));
        };
        kernels.push(Kernel { js_global_name, inputs, output, invoke: d.invoke, free });
    }
    let n = kernels.len();
    let mut extensions = EXTENSIONS.lock_recover();
    extensions.retain(|(name, _)| name != extension);
    extensions.push((extension.to_string(), kernels));
    Ok(n)
}

/// Whether `extension` is registered.
pub fn is_registered(extension: &str) -> bool {
    EXTENSIONS.lock_recover().iter().any(|(name, _)| name == extension)
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c == '_' || c == '$' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c == '$' || c.is_ascii_alphanumeric())
}

/// Binds every kernel of `extension` as a global in the context's current
/// realm. Returns how many were bound (0 when the extension is not
/// registered: the module then runs its JS fallbacks).
pub(crate) fn bind(
    extension: &str,
    context: &mut Context,
    charge: fn(u64) -> JsResult<()>,
) -> Result<usize, String> {
    let kernels = {
        let extensions = EXTENSIONS.lock_recover();
        match extensions.iter().find(|(name, _)| name == extension) {
            Some((_, kernels)) => kernels.clone(),
            None => return Ok(0),
        }
    };
    for kernel in &kernels {
        let arity = kernel.inputs.len();
        let name = JsString::from(kernel.js_global_name.as_str());
        let k = kernel.clone();
        // SAFETY: the closure captures only plain data and function pointers
        // (no GC-traced values), so it needs no tracing.
        let function = unsafe {
            NativeFunction::from_closure(move |_this, args, context| {
                call_kernel(&k, args, context, charge)
            })
        };
        context
            .register_global_builtin_callable(name, arity, function)
            .map_err(|e| format!("bind {}: {e}", kernel.js_global_name))?;
    }
    Ok(kernels.len())
}

/// Frees a kernel buffer when dropped.
struct BufferGuard {
    buffer: KernelBuffer,
    free: KernelFreeFn,
}

impl Drop for BufferGuard {
    fn drop(&mut self) {
        if !self.buffer.data.is_null() {
            // SAFETY: the buffer came from this table's kernel and is freed once.
            unsafe { (self.free)(self.buffer.data, self.buffer.capacity) };
        }
    }
}

fn type_error(msg: impl Into<String>) -> boa_engine::JsError {
    JsNativeError::typ().with_message(msg.into()).into()
}

/// The bytes a typed array (or `ArrayBuffer`) views, and its kind.
fn typed_bytes(value: &JsValue, context: &mut Context) -> (Vec<u8>, Option<TypedArrayKind>) {
    let Some(object) = value.as_object() else {
        return (Vec::new(), None);
    };
    if let Ok(array) = JsTypedArray::from_object(object.clone()) {
        let kind = array.kind();
        let (Ok(buffer), Ok(offset), Ok(len)) =
            (array.buffer(context), array.byte_offset(context), array.byte_length(context))
        else {
            return (Vec::new(), kind);
        };
        let Some(buffer) = buffer.as_object().and_then(|o| JsArrayBuffer::from_object(o).ok())
        else {
            return (Vec::new(), kind);
        };
        let Some(data) = buffer.data() else {
            return (Vec::new(), kind);
        };
        let end = offset.saturating_add(len).min(data.len());
        return (data[offset.min(end)..end].to_vec(), kind);
    }
    if let Ok(buffer) = JsArrayBuffer::from_object(object) {
        if let Some(data) = buffer.data() {
            return (data.to_vec(), None);
        }
    }
    (Vec::new(), None)
}

/// Marshals `args` per the kernel's inputs into scalars and owned slices.
fn marshal(
    kernel: &Kernel,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<(Vec<f64>, Vec<Vec<u8>>)> {
    let mut scalars = Vec::new();
    let mut slices = Vec::new();
    for (i, input) in kernel.inputs.iter().enumerate() {
        let arg = args.get(i).cloned().unwrap_or(JsValue::undefined());
        match input {
            Input::Number => scalars.push(if arg.is_undefined() {
                f64::NAN
            } else if let Some(b) = arg.as_boolean() {
                if b {
                    1.0
                } else {
                    0.0
                }
            } else {
                arg.to_number(context)?
            }),
            Input::Bytes => slices.push(typed_bytes(&arg, context).0),
            Input::U32Indices => {
                let (bytes, kind) = typed_bytes(&arg, context);
                slices.push(match kind {
                    Some(TypedArrayKind::Uint16) => bytes
                        .chunks_exact(2)
                        .flat_map(|c| u32::from(u16::from_ne_bytes([c[0], c[1]])).to_ne_bytes())
                        .collect(),
                    Some(TypedArrayKind::Uint32) => bytes,
                    _ => Vec::new(),
                });
            }
            Input::Indices => {
                let (bytes, kind) = typed_bytes(&arg, context);
                scalars.push(if kind == Some(TypedArrayKind::Uint16) { 1.0 } else { 0.0 });
                slices.push(bytes);
            }
            Input::Utf8 => slices.push(if arg.is_null_or_undefined() {
                Vec::new()
            } else {
                arg.to_string(context)?.to_std_string_escaped().into_bytes()
            }),
            Input::NumberArray => {
                let mut bytes = Vec::new();
                if let Some(array) = arg.as_object().and_then(|o| JsArray::from_object(o).ok()) {
                    let len = array.length(context)?;
                    for i in 0..len {
                        let v = array.at(i as i64, context)?.as_number().unwrap_or(0.0);
                        bytes.extend_from_slice(&v.to_ne_bytes());
                    }
                }
                slices.push(bytes);
            }
            Input::EntryList => {
                let mut packed = Vec::new();
                if let Some(object) = arg.as_object() {
                    let array = JsArray::from_object(object)
                        .map_err(|_| type_error("entry list must be an array"))?;
                    let len = array.length(context)?;
                    let count = u32::try_from(len).map_err(|_| type_error("too many entries"))?;
                    packed.extend_from_slice(&count.to_le_bytes());
                    for i in 0..len {
                        let item = array.at(i as i64, context)?;
                        let item = item
                            .as_object()
                            .ok_or_else(|| type_error("entry must be an object"))?;
                        let name = item
                            .get(js_string!("filename"), context)?
                            .as_string()
                            .map(|s| s.to_std_string_escaped())
                            .unwrap_or_else(|| format!("file_{i}"));
                        let data = typed_bytes(&item.get(js_string!("data"), context)?, context).0;
                        let (Ok(name_len), Ok(data_len)) =
                            (u32::try_from(name.len()), u32::try_from(data.len()))
                        else {
                            return Err(type_error("entry too large"));
                        };
                        packed.extend_from_slice(&name_len.to_le_bytes());
                        packed.extend_from_slice(name.as_bytes());
                        packed.extend_from_slice(&data_len.to_le_bytes());
                        packed.extend_from_slice(&data);
                    }
                }
                slices.push(packed);
            }
        }
    }
    Ok((scalars, slices))
}

fn array_buffer(bytes: &[u8], context: &mut Context) -> JsResult<JsArrayBuffer> {
    let mut aligned = AlignedVec::with_capacity(64, bytes.len());
    aligned.extend_from_slice(bytes);
    JsArrayBuffer::from_byte_block(aligned, context)
}

fn u8_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    Ok(JsUint8Array::from_array_buffer(array_buffer(bytes, context)?, context)?.into())
}

fn f32_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    if bytes.len() % 4 != 0 {
        return Err(type_error("kernel returned a misaligned f32 array"));
    }
    Ok(JsFloat32Array::from_array_buffer(array_buffer(bytes, context)?, context)?.into())
}

fn u16_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    if bytes.len() % 2 != 0 {
        return Err(type_error("kernel returned a misaligned u16 array"));
    }
    Ok(JsUint16Array::from_array_buffer(array_buffer(bytes, context)?, context)?.into())
}

fn u32_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    if bytes.len() % 4 != 0 {
        return Err(type_error("kernel returned a misaligned u32 array"));
    }
    Ok(JsUint32Array::from_array_buffer(array_buffer(bytes, context)?, context)?.into())
}

/// `bytes[at..at + n]`, or a TypeError when the kernel's output is too short.
fn take(bytes: &[u8], at: usize, n: usize) -> JsResult<&[u8]> {
    at.checked_add(n)
        .and_then(|end| bytes.get(at..end))
        .ok_or_else(|| type_error("kernel returned a truncated buffer"))
}

fn read_u32(bytes: &[u8], at: usize) -> JsResult<usize> {
    let b = take(bytes, at, 4)?;
    Ok(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn read_f64(bytes: &[u8], at: usize) -> JsResult<f64> {
    let b = take(bytes, at, 8)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(b);
    Ok(f64::from_ne_bytes(a))
}

/// Converts a kernel's output bytes to the JS value its output kind names.
fn unmarshal(
    output: Output,
    bytes: &[u8],
    is_null: bool,
    context: &mut Context,
) -> JsResult<JsValue> {
    let nullable_empty = is_null || bytes.is_empty();
    match output {
        Output::Geometry => {
            let lens = [
                read_u32(bytes, 0)?,
                read_u32(bytes, 4)?,
                read_u32(bytes, 8)?,
                read_u32(bytes, 12)?,
            ];
            let mut at = 16;
            let mut parts = Vec::with_capacity(4);
            for (i, len) in lens.into_iter().enumerate() {
                let n = len.checked_mul(4).ok_or_else(|| type_error("geometry too large"))?;
                let slice = take(bytes, at, n)?;
                at += n;
                parts.push(if i == 3 {
                    u32_array(slice, context)?
                } else {
                    f32_array(slice, context)?
                });
            }
            let object = JsObject::with_object_proto(context.intrinsics());
            for (key, value) in ["positions", "normals", "uvs", "indices"].into_iter().zip(parts) {
                object.set(JsString::from(key), value, false, context)?;
            }
            Ok(object.into())
        }
        Output::F32 => f32_array(bytes, context),
        Output::Indices => {
            if bytes.len() < 4 {
                return u16_array(&[], context);
            }
            if bytes[0] != 0 {
                u32_array(&bytes[4..], context)
            } else {
                u16_array(&bytes[4..], context)
            }
        }
        Output::U8 => u8_array(bytes, context),
        Output::U8OrNull => {
            if nullable_empty {
                Ok(JsValue::null())
            } else {
                u8_array(&bytes[1..], context)
            }
        }
        Output::Utf8 => Ok(JsString::from(String::from_utf8_lossy(bytes).as_ref()).into()),
        Output::U32 => Ok(JsValue::new(read_u32(bytes, 0)? as u32)),
        Output::Maps3OrNull | Output::Maps2OrNull => {
            if nullable_empty || bytes.len() < 4 {
                return Ok(JsValue::null());
            }
            let m = read_u32(bytes, 0)?;
            let count = if output == Output::Maps3OrNull { 3 } else { 2 };
            let mut maps = Vec::with_capacity(count);
            for i in 0..count {
                maps.push(u8_array(take(bytes, 4 + i * m, m)?, context)?);
            }
            Ok(JsArray::from_iter(maps, context).into())
        }
        Output::PngUriOrNull => {
            if nullable_empty || bytes.len() < 32 {
                return Ok(JsValue::null());
            }
            let rgba = [
                read_f64(bytes, 0)?,
                read_f64(bytes, 8)?,
                read_f64(bytes, 16)?,
                read_f64(bytes, 24)?,
            ];
            let uri = JsString::from(String::from_utf8_lossy(&bytes[32..]).as_ref());
            let mut items = vec![JsValue::from(uri)];
            items.extend(rgba.into_iter().map(JsValue::new));
            Ok(JsArray::from_iter(items, context).into())
        }
        Output::PngRgbaOrNull => {
            if nullable_empty || bytes.len() < 8 {
                return Ok(JsValue::null());
            }
            let w = read_u32(bytes, 0)? as u32;
            let h = read_u32(bytes, 4)? as u32;
            let rgba = u8_array(&bytes[8..], context)?;
            Ok(JsArray::from_iter([JsValue::new(w), JsValue::new(h), rgba], context).into())
        }
    }
}

fn call_kernel(
    kernel: &Kernel,
    args: &[JsValue],
    context: &mut Context,
    charge: fn(u64) -> JsResult<()>,
) -> JsResult<JsValue> {
    let (scalars, slices) = marshal(kernel, args, context)?;
    let in_bytes: usize = slices.iter().map(Vec::len).sum();
    charge(1 + (in_bytes / 1024) as u64)?;
    let c_slices: Vec<KernelSlice> =
        slices.iter().map(|s| KernelSlice { data: s.as_ptr(), len: s.len() }).collect();
    // SAFETY: the table was registered with the guarantee that `invoke` stays
    // valid; the scalar and slice arrays outlive the call.
    let buffer = unsafe {
        (kernel.invoke)(scalars.as_ptr(), scalars.len(), c_slices.as_ptr(), c_slices.len())
    };
    let guard = BufferGuard { buffer, free: kernel.free };
    if guard.buffer.status != KERNEL_OK {
        let msg = format!("{} failed with status {}", kernel.js_global_name, guard.buffer.status);
        return Err(if guard.buffer.status == KERNEL_ERR_QUOTA_EXCEEDED {
            JsNativeError::range().with_message(msg).into()
        } else {
            type_error(msg)
        });
    }
    let is_null = guard.buffer.data.is_null();
    let bytes: &[u8] = if is_null || guard.buffer.len == 0 {
        &[]
    } else {
        // SAFETY: a successful buffer holds `len` initialized bytes at `data`.
        unsafe { std::slice::from_raw_parts(guard.buffer.data, guard.buffer.len) }
    };
    charge((bytes.len() / 1024) as u64)?;
    unmarshal(kernel.output, bytes, is_null, context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_signatures() {
        assert_eq!(
            parse_signature("(f,f,f)->geom"),
            Some((vec![Input::Number; 3], Output::Geometry))
        );
        assert_eq!(parse_signature("()->u32"), Some((vec![], Output::U32)));
        assert_eq!(
            parse_signature("(b,u32s,i,s,a,z)->maps3?"),
            Some((
                vec![
                    Input::Bytes,
                    Input::U32Indices,
                    Input::Indices,
                    Input::Utf8,
                    Input::NumberArray,
                    Input::EntryList
                ],
                Output::Maps3OrNull
            ))
        );
        assert_eq!(parse_signature("(q)->u8"), None);
        assert_eq!(parse_signature("(f)->nope"), None);
        assert_eq!(parse_signature("f->u8"), None);
    }

    #[test]
    fn identifiers() {
        assert!(is_identifier("__three_live_native_box__"));
        assert!(is_identifier("$k1"));
        assert!(!is_identifier("1k"));
        assert!(!is_identifier("a.b"));
        assert!(!is_identifier(""));
    }

    // A two-kernel library: `__test_sum__(f,f)->u32` and `__test_echo__(b)->u8?`.
    static FREED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    unsafe extern "C" fn sum(
        s: *const f64,
        n: usize,
        _: *const KernelSlice,
        _: usize,
    ) -> KernelBuffer {
        // SAFETY: the binder passes `n` scalars.
        let scalars = unsafe { std::slice::from_raw_parts(s, n) };
        let v = (scalars[0] + scalars[1]) as u32;
        let mut bytes = v.to_ne_bytes().to_vec().into_boxed_slice();
        let out = KernelBuffer { data: bytes.as_mut_ptr(), len: 4, capacity: 4, status: KERNEL_OK };
        std::mem::forget(bytes);
        out
    }

    unsafe extern "C" fn echo(
        _: *const f64,
        _: usize,
        sl: *const KernelSlice,
        n: usize,
    ) -> KernelBuffer {
        // SAFETY: the binder passes `n` slices.
        let slices = unsafe { std::slice::from_raw_parts(sl, n) };
        if slices[0].len == 0 {
            return KernelBuffer {
                data: std::ptr::null_mut(),
                len: 0,
                capacity: 0,
                status: KERNEL_OK,
            };
        }
        // SAFETY: the slice points to `len` bytes.
        let input = unsafe { std::slice::from_raw_parts(slices[0].data, slices[0].len) };
        let mut v = vec![1u8];
        v.extend_from_slice(input);
        let mut b = v.into_boxed_slice();
        let len = b.len();
        let out = KernelBuffer { data: b.as_mut_ptr(), len, capacity: len, status: KERNEL_OK };
        std::mem::forget(b);
        out
    }

    unsafe extern "C" fn free(data: *mut u8, capacity: usize) {
        FREED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // SAFETY: `data` is a leaked boxed slice of `capacity` bytes.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, capacity)) });
    }

    struct Table([KernelDescriptor; 2]);
    // SAFETY: the table holds only static strings and function pointers.
    unsafe impl Sync for Table {}

    static TABLE: Table = Table([
        KernelDescriptor {
            kernel_id: 1,
            name: c"sum".as_ptr(),
            js_global_name: c"__test_sum__".as_ptr(),
            signature: c"(f,f)->u32".as_ptr(),
            fn_ptr: std::ptr::null(),
            invoke: sum,
        },
        KernelDescriptor {
            kernel_id: 2,
            name: c"echo".as_ptr(),
            js_global_name: c"__test_echo__".as_ptr(),
            signature: c"(b)->u8?".as_ptr(),
            fn_ptr: std::ptr::null(),
            invoke: echo,
        },
    ]);

    fn no_charge(_: u64) -> JsResult<()> {
        Ok(())
    }

    #[test]
    fn binds_and_calls_a_table() {
        // SAFETY: TABLE is static.
        let n = unsafe { register_table("test_ext", TABLE.0.as_ptr(), 2, 1, free) }.unwrap();
        assert_eq!(n, 2);
        assert!(is_registered("test_ext"));
        // SAFETY: as above.
        assert!(unsafe { register_table("bad", TABLE.0.as_ptr(), 2, 2, free) }.is_err());

        let mut context = Context::default();
        assert_eq!(bind("test_ext", &mut context, no_charge).unwrap(), 2);
        assert_eq!(bind("missing", &mut context, no_charge).unwrap(), 0);
        let v = context.eval(boa_engine::Source::from_bytes(b"__test_sum__(40, 2)")).unwrap();
        assert_eq!(v.as_number(), Some(42.0));
        let v = context
            .eval(boa_engine::Source::from_bytes(
                b"const r = __test_echo__(new Uint8Array([7, 8])); r.length * 100 + r[0] * 10 + r[1]",
            ))
            .unwrap();
        assert_eq!(v.as_number(), Some(278.0));
        let v = context
            .eval(boa_engine::Source::from_bytes(b"__test_echo__(new Uint8Array(0)) === null"))
            .unwrap();
        assert_eq!(v.as_boolean(), Some(true));
        assert!(FREED.load(std::sync::atomic::Ordering::SeqCst) >= 2);
    }

    #[test]
    fn rejects_truncated_outputs() {
        let mut context = Context::default();
        assert!(unmarshal(Output::Geometry, &[1, 0, 0, 0], false, &mut context).is_err());
        assert!(unmarshal(Output::U32, &[1, 2], false, &mut context).is_err());
        assert!(unmarshal(Output::F32, &[1, 2, 3], false, &mut context).is_err());
        let maps = unmarshal(Output::Maps2OrNull, &[], true, &mut context).unwrap();
        assert!(maps.is_null());
    }
}
