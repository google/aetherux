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

//! JNI natives for package script modules (`script_modules.rs`), bound to
//! `com.google.aetherux.render.ScriptModules` from `JNI_OnLoad`. Byte formats
//! are `script_module_wire.rs`.

use super::*;

/// Binds the `ScriptModules` natives. The class is optional: an app that
/// strips it (no package declares script modules) loads without them.
pub(crate) fn register_script_modules(
    env: &mut JNIEnv,
) -> Result<(), jni_onload::RegistrationError> {
    let class_name = "com/google/aetherux/render/ScriptModules";
    let Some(class) = jni_onload::find_optional_class(env, class_name) else {
        return Ok(());
    };
    let methods = [
        NativeMethod {
            name: "nativeRegister".into(),
            sig: "(Ljava/lang/String;[BLjava/lang/String;[B)Ljava/lang/String;".into(),
            fn_ptr: nativeScriptModuleRegister as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeUnregister".into(),
            sig: "(Ljava/lang/String;)V".into(),
            fn_ptr: nativeScriptModuleUnregister as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCall".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;[B)[B".into(),
            fn_ptr: nativeScriptModuleCall as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterKernelLibrary".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeScriptRegisterKernelLibrary as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIndexSourcePaths".into(),
            sig: "(Ljava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeScriptIndexSourcePaths as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterIndex".into(),
            sig: "(Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeScriptRegisterIndex as *mut std::ffi::c_void,
        },
    ];
    let result = jni_onload::register_methods(env, class_name, &class, &methods);
    let _ = env.delete_local_ref(class);
    result
}

/// `null` on success, else the error message.
fn error_or_null(env: &mut JNIEnv, result: Result<(), String>) -> jstring {
    match result {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => rust_str_to_jstring(env, &e),
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string())
}

fn panic_to_error<T>(run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|p| Err(format!("panic: {}", panic_text(&*p))))
}

/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptModuleRegister<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
    sources: JByteArray<'local>,
    limits_json: JString<'local>,
    kernel_extensions: JByteArray<'local>,
) -> jstring {
    let name = jstring_to_rust_string(&mut env, name);
    let sources = jbytearray_to_vec(&mut env, &sources);
    let limits = jstring_to_rust_string(&mut env, limits_json);
    let extensions = jbytearray_to_vec(&mut env, &kernel_extensions);
    let result = panic_to_error(|| {
        crate::script_modules::register_module_from_wire(&name, &sources, &limits, &extensions)
    });
    error_or_null(&mut env, result)
}

/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptModuleUnregister<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
) {
    let name = jstring_to_rust_string(&mut env, name);
    let _ = panic_to_error(|| {
        crate::script_modules::unregister_module(&name);
        Ok(())
    });
}

/// Returns the encoded result; `null` only if the result array can't be
/// allocated.
///
/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptModuleCall<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
    function_path: JString<'local>,
    args: JByteArray<'local>,
) -> jbyteArray {
    let name = jstring_to_rust_string(&mut env, name);
    let path = jstring_to_rust_string(&mut env, function_path);
    let args = jbytearray_to_vec(&mut env, &args);
    let encoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::script_modules::call_module_from_wire(&name, &path, &args)
    }))
    .unwrap_or_else(|p| {
        crate::script_module_wire::encode_result(Err(format!("panic: {}", panic_text(&*p))))
    });
    bytes_to_jbytearray(&mut env, &encoded)
}

/// The source paths a bundled index names, or `null` when it doesn't parse.
///
/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptIndexSourcePaths<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    index_json: JString<'local>,
) -> jni::sys::jobjectArray {
    let index = jstring_to_rust_string(&mut env, index_json);
    let Ok(paths) = panic_to_error(|| crate::script_modules::index_source_paths(&index)) else {
        return std::ptr::null_mut();
    };
    let Ok(len) = i32::try_from(paths.len()) else {
        return std::ptr::null_mut();
    };
    let array = match env.new_object_array(len, "java/lang/String", JObject::null()) {
        Ok(a) => a,
        Err(e) => {
            report_jni_failure(&mut env, "new_object_array(script paths)", &e);
            return std::ptr::null_mut();
        }
    };
    for (i, path) in paths.iter().enumerate() {
        let Ok(js) = env.new_string(path) else {
            clear_pending_exception(&mut env);
            return std::ptr::null_mut();
        };
        if env.set_object_array_element(&array, i as i32, &js).is_err() {
            clear_pending_exception(&mut env);
            return std::ptr::null_mut();
        }
        let _ = env.delete_local_ref(js);
    }
    array.into_raw()
}

/// Registers every module in a bundled index; `contents` holds the files
/// `nativeIndexSourcePaths` named, in order. `null` on success, else the error.
///
/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptRegisterIndex<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    index_json: JString<'local>,
    contents: JObjectArray<'local>,
) -> jstring {
    let index = jstring_to_rust_string(&mut env, index_json);
    let contents =
        if contents.is_null() { Vec::new() } else { jarray_to_strings(&mut env, &contents) };
    let result = panic_to_error(|| crate::script_modules::register_index(&index, contents));
    error_or_null(&mut env, result.map(|_| ()))
}

/// Registers the kernel table exported by an already loaded native library
/// (`System.loadLibrary` first): `table_symbol` is
/// `const Descriptor* (*)(size_t* out_count)`, `abi_symbol` is
/// `uint32_t (*)(void)` and `free_symbol` is `void (*)(uint8_t*, size_t)`.
/// Returns `null` on success, else the error message.
///
/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread. The named
/// library must export the three symbols with those signatures.
#[no_mangle]
pub unsafe extern "system" fn nativeScriptRegisterKernelLibrary<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    extension: JString<'local>,
    library: JString<'local>,
    table_symbol: JString<'local>,
    abi_symbol: JString<'local>,
    free_symbol: JString<'local>,
) -> jstring {
    let extension = jstring_to_rust_string(&mut env, extension);
    let library = jstring_to_rust_string(&mut env, library);
    let table_symbol = jstring_to_rust_string(&mut env, table_symbol);
    let abi_symbol = jstring_to_rust_string(&mut env, abi_symbol);
    let free_symbol = jstring_to_rust_string(&mut env, free_symbol);
    let result = panic_to_error(|| {
        // SAFETY: forwarded from the caller.
        unsafe {
            register_kernel_library(&extension, &library, &table_symbol, &abi_symbol, &free_symbol)
        }
    });
    error_or_null(&mut env, result.map(|_| ()))
}

/// `dlopen`s `library` (already loaded, so this only takes a reference that is
/// never released) and registers its kernel table.
///
/// # Safety
/// The symbols must have the signatures [`nativeScriptRegisterKernelLibrary`]
/// documents.
unsafe fn register_kernel_library(
    extension: &str,
    library: &str,
    table_symbol: &str,
    abi_symbol: &str,
    free_symbol: &str,
) -> Result<usize, String> {
    use std::ffi::{c_void, CString};
    let cstr = |s: &str| CString::new(s).map_err(|_| format!("{s:?} contains a NUL"));
    let library_c = cstr(library)?;
    // SAFETY: a valid C string; the handle is intentionally never closed, so
    // the table and free function stay valid for the life of the process.
    let handle = unsafe { libc::dlopen(library_c.as_ptr(), libc::RTLD_NOW) };
    if handle.is_null() {
        return Err(format!("dlopen({library}) failed; load it with System.loadLibrary first"));
    }
    let sym = |name: &str| -> Result<*mut c_void, String> {
        let name_c = cstr(name)?;
        // SAFETY: `handle` is a live library handle and `name_c` a C string.
        let p = unsafe { libc::dlsym(handle, name_c.as_ptr()) };
        if p.is_null() {
            Err(format!("{library} does not export {name}"))
        } else {
            Ok(p)
        }
    };
    let table_fn = sym(table_symbol)?;
    let abi_fn = sym(abi_symbol)?;
    let free_fn = sym(free_symbol)?;
    // SAFETY: the caller guarantees the signatures.
    let abi_fn: extern "C" fn() -> u32 = unsafe { std::mem::transmute(abi_fn) };
    // SAFETY: as above.
    let table_fn: extern "C" fn(*mut usize) -> *const c_void =
        unsafe { std::mem::transmute(table_fn) };
    let abi = abi_fn();
    let mut count = 0usize;
    let table = table_fn(&mut count);
    if table.is_null() {
        return Err(format!("{library}: {table_symbol} returned no table"));
    }
    // SAFETY: the library guarantees `table` holds `count` descriptors and
    // `free_fn` frees its buffers; the library is never unloaded.
    unsafe { crate::script_modules::register_kernel_table(extension, table, count, abi, free_fn) }
}
