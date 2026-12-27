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

use crate::{
    AetherHostState, AotEngine, LayoutCache, LockRecover, RouteParam, Router,
    ShellNavigationCommand, StateChangeListener, StateStore,
};
use jni::objects::{JByteArray, JClass, JLongArray, JObject, JObjectArray, JString};
use jni::sys::{
    jboolean, jbyteArray, jdouble, jfloat, jint, jlong, jlongArray, jobject, jobjectArray, jsize,
    jstring,
};
use jni::JNIEnv;
use jni::NativeMethod;
use protobuf::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

// Macro to automatically handle JNI calling convention difference for @CriticalNative methods
// between Android/ART (excludes JNIEnv/jclass) and Host JVM/Robolectric (includes JNIEnv/jclass).
//
// Outer attributes are forwarded onto both generated items, so a `///` comment
// written on the invocation reaches rustdoc. Without the forwarding rustc
// discards it and warns `unused_doc_comment`, which is how the justifications
// on these entry points were being silently thrown away.
//
// On Android the body is compiled as an inner function and its result goes
// through [`CriticalReturn`] before it leaves the export, so that a `jint`
// reaches ART zero-extended to the full register. See `CriticalReturn` for why
// that is load-bearing.
macro_rules! critical_fn {
    ($(#[$meta:meta])* $vis:vis fn $name:ident ( $($arg:ident : $ty:ty),* ) -> $ret:ty $body:block) => {
        $(#[$meta])*
        #[no_mangle]
        #[cfg(target_os = "android")]
        pub unsafe extern "system" fn $name(
            $($arg : $ty),*
        ) -> <$ret as crate::jni_bridge::CriticalReturn>::Abi {
            #[inline(always)]
            #[allow(unused_unsafe)]
            unsafe fn body( $($arg : $ty),* ) -> $ret $body
            crate::jni_bridge::CriticalReturn::into_abi(body( $($arg),* ))
        }

        $(#[$meta])*
        #[no_mangle]
        #[cfg(not(target_os = "android"))]
        pub unsafe extern "system" fn $name(
            _env: jni::JNIEnv,
            _class: jni::objects::JClass,
            $($arg : $ty),*
        ) -> $ret $body
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident ( $($arg:ident : $ty:ty),* ) $body:block) => {
        critical_fn!($(#[$meta])* $vis fn $name ( $($arg : $ty),* ) -> () $body);
    };
}

/// Normalises a `@CriticalNative` return value into the register image ART's
/// compiled code expects.
///
/// ART's x86-64 and arm64 code generators keep an `int` in a 64-bit register
/// with the upper 32 bits **zero** -- every 32-bit instruction they emit
/// (`movl`, `addl`, `w`-register writes) establishes that for free -- and they
/// rely on it: x86-64 `HPackedSwitch` indexes its jump table with the full
/// 64-bit register after a 32-bit range check, and arm64 `HArrayGet`/`HArraySet`
/// address with `XRegisterFrom(index)` after a 32-bit bounds check.
///
/// The native C ABI makes no such promise. SysV x86-64 and AAPCS64 both leave
/// the upper half of an `int` return *unspecified*, and ART's direct
/// `@CriticalNative` call path (`CodePtrLocation::kCallCriticalNative`) only
/// re-extends `boolean`/`byte`/`char`/`short` results, not `int` (see
/// `code_generator_x86_64.cc` / `code_generator_arm64.cc`, "Zero-/sign-extend
/// the result when needed due to native and managed ABI mismatch"). No
/// `@FastNative` native here returns `int`, and the two plain natives that do
/// (`nativeGetMemoryStats`, `nativeEntityArenaGetCapacity`) go through ART's
/// full JNI transition rather than a direct call.
///
/// So a dirty upper half from a critical native flows straight into managed
/// code. That is not hypothetical: `node_type` returns the upb enum getter's
/// result untouched, the getter returns its `int32` out of a 64-bit
/// `upb_MessageValue` union whose upper half holds pointer bits, and the JIT
/// fed that register to `NodeType.forNumber`'s jump table, faulting with
/// `SIGSEGV SI_KERNEL` (a non-canonical address) on the x86-64 emulator.
///
/// Returning the `jint` as a zero-extended `u64` on 64-bit targets makes the
/// full register well defined. ART reads only the low 32 bits it asked for,
/// and on 32-bit targets there is no upper half to clean, so there the value
/// passes through unchanged. Every other return type is already fine:
/// `jboolean` is re-extended by ART itself, and `jlong`/`jfloat`/`jdouble` fill
/// their registers.
pub trait CriticalReturn {
    /// The type the `extern` function actually returns.
    type Abi;
    /// Converts the Rust-level result into its ABI form.
    fn into_abi(self) -> Self::Abi;
}

#[cfg(target_pointer_width = "64")]
impl CriticalReturn for jint {
    type Abi = u64;
    #[inline(always)]
    fn into_abi(self) -> u64 {
        // `as u32` first: zero-extension, not sign-extension, is what ART's
        // 32-bit instructions would have produced for a negative int too.
        self as u32 as u64
    }
}

#[cfg(not(target_pointer_width = "64"))]
impl CriticalReturn for jint {
    type Abi = jint;
    #[inline(always)]
    fn into_abi(self) -> jint {
        self
    }
}

macro_rules! critical_return_identity {
    ($($t:ty),*) => {
        $(
            impl CriticalReturn for $t {
                type Abi = $t;
                #[inline(always)]
                fn into_abi(self) -> $t {
                    self
                }
            }
        )*
    };
}
critical_return_identity!(jlong, jboolean, jfloat, jdouble, ());

// =============================================================================
// Diagnostics
// =============================================================================
//
// `eprintln!` goes to stderr, and on Android stderr is /dev/null unless the
// process was started from a shell. Every diagnostic in this file used to be
// invisible in production for exactly that reason.
//
// The routing lives in `crate::platform_log` rather than here, because the
// problem is not specific to the bridge: `lib.rs` and `boa_runtime.rs` are
// linked into the same `.so` and were writing to the same `/dev/null`. The
// `log_error!` / `log_info!` macros this file uses are `#[macro_export]`ed from
// there and so are in scope unqualified.

// =============================================================================
// Handle tables
// =============================================================================
//
// Java used to hand raw `Arc::into_raw` addresses back across the boundary and
// native code dereferenced them unchecked. That makes every native entry point
// a use-after-free primitive reachable from ordinary Kotlin: once the owning
// wrapper is closed the address is freed, but any `Long` copy of it -- in a
// field, in a composable, in the `activeViewportPtr` global -- still resolves
// to the same `&*(ptr as *const T)`.
//
// A `jlong` from Java is untrusted input. It is not enough for it to have been
// valid when we minted it; it has to still be valid now, and it has to still
// refer to the *same* object. So the `jlong` is no longer an address at all:
// it is a generation-tagged index into a slot table, the same fail-closed
// scheme `UpbNodeTree` already uses for node handles.
//
//   handle = (generation << 32) | slot_index,  generation >= 1
//
// Recycling a slot bumps its generation, so every handle minted against the
// previous occupant stops resolving. Lookup is a bounds check, an atomic load
// of the generation, and an `arc_swap` load -- no locking, no hashing, and
// bounded time, which is what keeps it legal on the `@CriticalNative` paths in
// `jni_node_tree` and the generated accessors.
//
// The table also fixes the ownership story: the slot holds the `Arc`, so
// "close" means "release the slot" rather than "reconstruct an `Arc` from an
// integer and hope the refcount is what we think it is".

/// Number of live objects of each kind the process can hold at once.
///
/// Generous: these are per-screen objects and an app holds a handful. Sized so
/// that churn from repeated navigation cannot exhaust a table before the
/// closed entries are released.
pub(crate) const HANDLE_TABLE_CAPACITY: usize = 256;

/// The `jlong` value meaning "no object". Matches the Kotlin `0L` sentinel.
pub const INVALID_HANDLE: jlong = 0;

pub(crate) struct HandleSlot<T> {
    /// Bumped on every claim and every release, so a handle minted against a
    /// previous occupant fails the equality check below.
    pub(crate) generation: std::sync::atomic::AtomicU32,
    pub(crate) value: arc_swap::ArcSwapOption<T>,
}

/// A fixed-capacity, generation-tagged table of live native objects.
pub struct HandleTable<T> {
    pub(crate) slots: Vec<HandleSlot<T>>,
    /// Guards slot claim/release and therefore every generation mutation, so
    /// the lock-free readers only ever observe a generation that is settled.
    /// Taken on create/destroy only, never on the lookup path.
    pub(crate) allocator: Mutex<usize>,
}

impl<T> HandleTable<T> {
    pub(crate) fn new() -> Self {
        let mut slots = Vec::with_capacity(HANDLE_TABLE_CAPACITY);
        for _ in 0..HANDLE_TABLE_CAPACITY {
            slots.push(HandleSlot {
                generation: std::sync::atomic::AtomicU32::new(0),
                value: arc_swap::ArcSwapOption::empty(),
            });
        }
        Self { slots, allocator: Mutex::new(0) }
    }

    #[inline]
    pub(crate) fn decode(handle: jlong) -> Option<(usize, u32)> {
        // Negative and zero are both "no object": zero is the Kotlin sentinel,
        // and a negative handle can only come from a caller fabricating one.
        if handle <= 0 {
            return None;
        }
        let raw = handle as u64;
        let generation = (raw >> 32) as u32;
        if generation == 0 {
            return None;
        }
        Some(((raw & 0xFFFF_FFFF) as usize, generation))
    }

    #[inline]
    pub(crate) fn encode(index: usize, generation: u32) -> jlong {
        (((generation as u64) << 32) | (index as u64 & 0xFFFF_FFFF)) as jlong
    }

    /// Claims a slot for `value`, returning its handle, or [`INVALID_HANDLE`]
    /// if the table is full.
    ///
    /// A full table means objects are being created without being closed. The
    /// caller surfaces that to Java as an allocation failure, which is both
    /// truthful and something a developer will notice immediately.
    pub fn insert(&self, value: std::sync::Arc<T>) -> jlong {
        let mut cursor = self.allocator.lock_recover();
        let n = self.slots.len();
        for probe in 0..n {
            let index = (*cursor + probe) % n;
            let Some(slot) = self.slots.get(index) else {
                continue;
            };
            if slot.value.load().is_some() {
                continue;
            }
            // Under `allocator`, so this read-modify-write cannot race another
            // claim or release.
            let mut generation =
                slot.generation.load(std::sync::atomic::Ordering::Relaxed).wrapping_add(1);
            if generation == 0 {
                // Generation 0 encodes "invalid handle", so skip it on wrap.
                generation = 1;
            }
            slot.generation.store(generation, std::sync::atomic::Ordering::Release);
            slot.value.store(Some(value));
            *cursor = (index + 1) % n;
            return Self::encode(index, generation);
        }
        INVALID_HANDLE
    }

    /// Runs `f` against the live object behind `handle`.
    ///
    /// Returns `None` for a handle that is malformed, out of range, or stale --
    /// which is what makes a use-after-free attempt a no-op returning a default
    /// rather than a read of freed memory.
    ///
    /// The `arc_swap` guard is held for the whole call, so a concurrent release
    /// cannot drop the object underneath `f`.
    #[inline]
    pub fn with<R>(&self, handle: jlong, f: impl FnOnce(&T) -> R) -> Option<R> {
        let (index, generation) = Self::decode(handle)?;
        let slot = self.slots.get(index)?;
        if slot.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
            return None;
        }
        let guard = slot.value.load();
        let value = guard.as_ref()?;
        // Re-check after the load: had the slot been recycled in between, the
        // object now in hand belongs to a different owner and must not be used.
        if slot.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
            return None;
        }
        Some(f(value))
    }

    /// Clones the `Arc` behind `handle`, for callees that need ownership.
    ///
    /// Prefer [`HandleTable::with`] where a borrow will do: this pays an atomic
    /// increment that the borrowing form does not.
    pub fn get(&self, handle: jlong) -> Option<std::sync::Arc<T>> {
        let (index, generation) = Self::decode(handle)?;
        let slot = self.slots.get(index)?;
        if slot.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
            return None;
        }
        let value = slot.value.load_full()?;
        if slot.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
            return None;
        }
        Some(value)
    }

    /// Releases the slot behind `handle` and returns the object.
    ///
    /// Bumps the generation *before* clearing the value, so no handle can
    /// resolve against a slot that is mid-release. Idempotent: releasing an
    /// already-released handle returns `None` rather than double-freeing, which
    /// is what makes a double `close()` harmless.
    pub fn remove(&self, handle: jlong) -> Option<std::sync::Arc<T>> {
        let _allocator = self.allocator.lock_recover();
        let (index, generation) = Self::decode(handle)?;
        let slot = self.slots.get(index)?;
        if slot.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
            return None;
        }
        slot.generation
            .store(generation.wrapping_add(1).max(1), std::sync::atomic::Ordering::Release);
        slot.value.swap(None)
    }
}

lazy_static::lazy_static! {
    static ref STATE_STORE_HANDLES: HandleTable<StateStore> = HandleTable::new();
    static ref ENGINE_HANDLES: HandleTable<AotEngine> = HandleTable::new();
    static ref ROUTER_HANDLES: HandleTable<Router> = HandleTable::new();
    static ref VIEWPORT_HANDLES: HandleTable<AetherHostState> = HandleTable::new();
    static ref LAYOUT_CACHE_HANDLES: HandleTable<LayoutCache> = HandleTable::new();
}

/// Resolves a viewport handle and borrows the viewport for the call.
///
/// The entry point used by `jni_node_tree` and the generated node accessors,
/// which are `@CriticalNative` and so must not allocate, lock, or block. This
/// is a bounds check plus two atomic loads, which satisfies that.
#[inline]
pub fn with_viewport<R>(handle: jlong, f: impl FnOnce(&AetherHostState) -> R) -> Option<R> {
    VIEWPORT_HANDLES.with(handle, f)
}

/// Registers `viewport` as `nativeViewportStateCreate` does. For tests.
#[cfg(test)]
pub(crate) fn insert_viewport_for_test(viewport: std::sync::Arc<AetherHostState>) -> jlong {
    VIEWPORT_HANDLES.insert(viewport)
}

/// Releases `handle` as `nativeViewportStateDestroy` does. For tests.
#[cfg(test)]
pub(crate) fn destroy_viewport_for_test(handle: jlong) {
    let _ = VIEWPORT_HANDLES.remove(handle);
}

// =============================================================================
// Helper Functions
// =============================================================================

pub(crate) fn rust_str_to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(e) => {
            report_jni_failure(env, "new_string", &e);
            std::ptr::null_mut()
        }
    }
}

// =============================================================================
// Panic-free JNI error handling
// =============================================================================
//
// Every function in this file is an `extern "system"` entry point called
// directly by the JVM. Unwinding out of one of those is not recoverable: Rust
// inserts an abort shim at the boundary, so a panic here kills the host app
// outright *regardless of the panic strategy*. `-Cpanic=unwind` does not save
// us and neither does `catch_unwind` somewhere further in -- there is nothing
// between this frame and Java to catch anything.
//
// So the rule for this file is: no `unwrap`, no `expect`, no indexing that can
// be out of range. A failed JNI call is reported and degraded into a neutral
// value, exactly the way `rust_str_to_jstring` above already does it.
//
// Degrading is safe because every one of these failures is either OOM or a
// pending Java exception, and in both cases the JVM is about to take over
// anyway. What we must not do is *add* a Rust abort on top of a condition Java
// is already equipped to report.

/// Clears any pending Java exception on this thread.
///
/// Calling *any* JNI function with an exception pending is undefined behavior,
/// so this has to run before every subsequent JNI call on a failure path --
/// including before `throw_new`, which is itself a JNI call.
pub(crate) fn clear_pending_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Reports a failed JNI call and clears any pending Java exception.
///
/// Clearing matters: most `jni` crate errors leave an exception pending on the
/// thread, and calling further JNI functions with one pending is undefined
/// behavior. Since the whole point of these helpers is to keep going after a
/// failure, the exception has to be cleared before we do.
pub(crate) fn report_jni_failure(env: &mut JNIEnv, what: &str, err: &jni::errors::Error) {
    log_error!("Aether JNI: {} failed: {}", what, err);
    clear_pending_exception(env);
}

/// Returns the non-negative element count of `array`, or `None` if null or if
/// `GetArrayLength` failed (reporting and clearing any pending JNI exception).
pub(crate) fn jarray_len_nonneg<'local, A>(
    env: &mut JNIEnv<'local>,
    array: &A,
    what: &str,
) -> Option<i32>
where
    A: jni::objects::AsJArrayRaw<'local> + std::ops::Deref<Target = JObject<'local>>,
{
    if array.is_null() {
        return None;
    }
    match env.get_array_length(array) {
        Ok(len) => Some(len.max(0)),
        Err(e) => {
            report_jni_failure(env, what, &e);
            None
        }
    }
}

/// Throws a Java exception, clearing any pending one first.
///
/// `throw_new` is a JNI call like any other, so throwing while an exception is
/// already pending is undefined behavior. Every throw site in this file goes
/// through here so that ordering cannot be forgotten.
pub(crate) fn throw_java(env: &mut JNIEnv, class: &str, message: &str) {
    clear_pending_exception(env);
    if env.throw_new(class, message).is_err() {
        // Nothing left to escalate to: the caller is Java, and Java is the
        // thing that is not reachable right now.
        log_error!("Aether JNI: failed to throw {}: {}", class, message);
    }
}

/// Copies bytes into a new Java `byte[]`, or returns null on failure.
///
/// Null is the correct degraded value: the Kotlin/Java side already has to
/// handle a null return from these natives, and a null array is infinitely
/// preferable to aborting the process because an allocation failed.
pub(crate) fn bytes_to_jbytearray(env: &mut JNIEnv, bytes: &[u8]) -> jbyteArray {
    match env.byte_array_from_slice(bytes) {
        Ok(arr) => arr.into_raw(),
        Err(e) => {
            report_jni_failure(env, "byte_array_from_slice", &e);
            std::ptr::null_mut()
        }
    }
}

/// Reads a Java `byte[]` into a `Vec<u8>`, or returns empty on failure.
pub(crate) fn jbytearray_to_vec(env: &mut JNIEnv, array: &JByteArray) -> Vec<u8> {
    if array.is_null() {
        return Vec::new();
    }
    match env.convert_byte_array(array) {
        Ok(v) => v,
        Err(e) => {
            report_jni_failure(env, "convert_byte_array", &e);
            Vec::new()
        }
    }
}

pub(crate) fn jstring_to_rust_string(env: &mut JNIEnv, js: JString) -> String {
    if js.is_null() {
        return String::new();
    }
    // `map(String::from)` before the `match` so the borrow of `env` taken by
    // `get_string` has ended by the time the error arm needs `env` again.
    match env.get_string(&js).map(String::from) {
        Ok(s) => s,
        Err(e) => {
            report_jni_failure(env, "get_string", &e);
            String::new()
        }
    }
}

/// Converts a local reference known to hold a `java.lang.String` and releases it.
///
/// The read and the release are bundled so a caller in a loop cannot do one and
/// forget the other. `view` is a second, non-owning handle on the same local
/// reference -- `jstring_to_rust_string` only reads through it -- so the single
/// `delete_local_ref` below is the one and only release.
///
/// `from_string_array` says `obj` was read out of an array already verified to
/// be a `String[]` (see `is_string_array`), so the per-element class check
/// `get_string` does -- a `FindClass`, `GetObjectClass` and `IsAssignableFrom`
/// per string -- can be skipped. The JVM's array store check guarantees every
/// non-null element of a `String[]` is a `String`.
pub(crate) fn take_jstring(env: &mut JNIEnv, obj: JObject, from_string_array: bool) -> String {
    let view = unsafe { JString::from_raw(obj.as_raw() as jni::sys::jstring) };
    let s = if from_string_array && !view.is_null() {
        // SAFETY: `view` is a non-null element of a verified `String[]`.
        match unsafe { env.get_string_unchecked(&view) }.map(String::from) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(env, "get_string_unchecked", &e);
                String::new()
            }
        }
    } else {
        jstring_to_rust_string(env, view)
    };
    if let Err(e) = env.delete_local_ref(obj) {
        report_jni_failure(env, "delete_local_ref", &e);
    }
    s
}

/// `String[]`'s class, looked up once: `FindClass` is far costlier than the
/// `IsInstanceOf` that uses it, and a device profile showed it on every update.
pub(crate) static STRING_ARRAY_CLASS: std::sync::OnceLock<jni::objects::GlobalRef> =
    std::sync::OnceLock::new();

/// Whether `array`'s runtime class is `String[]`, checked once per array so its
/// elements can be read without a class check each (see `take_jstring`).
pub(crate) fn is_string_array(env: &mut JNIEnv, array: &JObjectArray) -> bool {
    let class = match STRING_ARRAY_CLASS.get() {
        Some(class) => class,
        None => {
            let global =
                env.find_class("[Ljava/lang/String;").and_then(|local| env.new_global_ref(local));
            match global {
                Ok(global) => STRING_ARRAY_CLASS.get_or_init(|| global),
                Err(e) => {
                    report_jni_failure(env, "find_class", &e);
                    return false;
                }
            }
        }
    };
    let class = <&JClass>::from(class.as_obj());
    match env.is_instance_of(array, class) {
        Ok(is) => is,
        Err(e) => {
            report_jni_failure(env, "is_instance_of", &e);
            false
        }
    }
}

/// Runs `f` inside a JNI local reference frame.
///
/// Every `JObject` a native produces occupies a slot in the thread's local
/// reference table. The table is small (the spec only guarantees 16 free slots;
/// ART's is larger but finite) and overflowing it aborts the process, so
/// anything that creates references in a loop has to bound them. A frame makes
/// that bound structural: everything created inside is released on exit,
/// whether `f` returns normally or bails early.
///
/// `capacity` is a hint for how many references `f` will create.
pub(crate) fn with_local_frame<R>(
    env: &mut JNIEnv,
    capacity: i32,
    default: R,
    f: impl FnOnce(&mut JNIEnv) -> R,
) -> R {
    match env.with_local_frame(capacity, |inner| Ok::<R, jni::errors::Error>(f(inner))) {
        Ok(value) => value,
        Err(e) => {
            report_jni_failure(env, "with_local_frame", &e);
            default
        }
    }
}

/// Walks a flattened `[k0, v0, k1, v1, ...]` Java string array into `C`.
///
/// `get_object_array_element` hands back a `JObject<'local>` tied to the env's
/// lifetime parameter, not to the `&mut` borrow, so no second `JNIEnv` is
/// needed to use `env` again inside the loop. Each iteration creates two
/// local references and releases them before the next one, so the live local
/// count stays bounded however long the array is.
///
/// Generic over the destination so each caller fills the collection it
/// actually wants, without an intermediate `Vec` of pairs. `make` is handed
/// the pair count so the collection can be sized once.
pub(crate) fn fold_jarray_pairs<C>(
    env: &mut JNIEnv,
    array: &JObjectArray,
    make: impl FnOnce(usize) -> C,
    mut push: impl FnMut(&mut C, String, String),
) -> C {
    if array.is_null() {
        return make(0);
    }
    let len = match env.get_array_length(array) {
        Ok(n) => n,
        Err(e) => {
            report_jni_failure(env, "get_array_length", &e);
            return make(0);
        }
    };
    let mut out = make((len as usize) / 2);
    let verified = is_string_array(env, array);
    // `i + 1 < len` rather than `i < len`: an odd length means the caller built
    // the array wrong, and dropping the widowed key beats reading past the end.
    let mut i = 0;
    while i + 1 < len {
        let k_obj = match env.get_object_array_element(array, i) {
            Ok(o) => o,
            Err(e) => {
                report_jni_failure(env, "get_object_array_element", &e);
                return out;
            }
        };
        let v_obj = match env.get_object_array_element(array, i + 1) {
            Ok(o) => o,
            Err(e) => {
                report_jni_failure(env, "get_object_array_element", &e);
                return out;
            }
        };
        let k = take_jstring(env, k_obj, verified);
        let v = take_jstring(env, v_obj, verified);
        push(&mut out, k, v);
        i += 2;
    }
    out
}

pub(crate) fn jarray_to_pairs(env: &mut JNIEnv, array: &JObjectArray) -> Vec<(String, String)> {
    fold_jarray_pairs(env, array, Vec::with_capacity, |pairs, k, v| pairs.push((k, v)))
}

pub(crate) fn jarray_to_hashmap(env: &mut JNIEnv, array: JObjectArray) -> HashMap<String, String> {
    fold_jarray_pairs(env, &array, HashMap::with_capacity, |map, k, v| {
        map.insert(k, v);
    })
}

/// Reads a Java `String[]` into a `Vec<String>`, releasing each local reference
/// as it goes so the live local count stays bounded however long the array is.
pub(crate) fn jarray_to_strings(env: &mut JNIEnv, array: &JObjectArray) -> Vec<String> {
    if array.is_null() {
        return Vec::new();
    }
    let len = match env.get_array_length(array) {
        Ok(n) => n,
        Err(e) => {
            report_jni_failure(env, "get_array_length", &e);
            return Vec::new();
        }
    };
    let mut out = Vec::with_capacity(len as usize);
    let verified = is_string_array(env, array);
    for i in 0..len {
        let obj = match env.get_object_array_element(array, i) {
            Ok(o) => o,
            Err(e) => {
                report_jni_failure(env, "get_object_array_element", &e);
                return out;
            }
        };
        out.push(take_jstring(env, obj, verified));
    }
    out
}

#[path = "jni_onload.rs"]
mod jni_onload;
#[path = "jni_script_modules.rs"]
mod jni_script_modules;
#[path = "jni_state_and_callbacks.rs"]
mod jni_state_and_callbacks;
#[path = "jni_viewport_and_cache.rs"]
mod jni_viewport_and_cache;

pub use jni_onload::*;
pub use jni_script_modules::*;
pub use jni_state_and_callbacks::*;
pub use jni_viewport_and_cache::*;
