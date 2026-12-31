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

//! Systrace (`atrace`) and `JNI_OnLoad` explicit native symbol registration.

use super::*;

// =============================================================================
// Systrace sections for library load
// =============================================================================

/// Scoped app-category systrace (`ATrace`) sections.
///
/// Compiled in only for Android builds with the `atrace` crate feature, which
/// the Android shared libraries enable under `--define=tracing=enabled`;
/// otherwise [`atrace::Section`] is a zero-sized no-op. When compiled in, an
/// untraced process pays one `ATrace_isEnabled` check per section.
pub(crate) mod atrace {
    use std::ffi::CStr;

    #[cfg(all(target_os = "android", feature = "atrace"))]
    mod sys {
        use std::os::raw::c_char;

        // NDK `<android/trace.h>`, API 23+ (the SDK's minimum is 26).
        #[link(name = "android")]
        extern "C" {
            pub fn ATrace_isEnabled() -> bool;
            pub fn ATrace_beginSection(section_name: *const c_char);
            pub fn ATrace_endSection();
        }
    }

    /// A trace section that ends when dropped.
    #[must_use = "the section ends as soon as the guard is dropped"]
    pub struct Section {
        /// Whether `ATrace_beginSection` ran, so tracing starting mid-section
        /// never ends a section this guard did not begin.
        #[cfg(all(target_os = "android", feature = "atrace"))]
        began: bool,
    }

    impl Section {
        /// Begins `name` if the process is being traced.
        #[inline(always)]
        pub fn begin(name: &'static CStr) -> Section {
            #[cfg(all(target_os = "android", feature = "atrace"))]
            {
                // SAFETY: plain NDK calls; `name` is NUL-terminated and
                // `'static`.
                let began = unsafe { sys::ATrace_isEnabled() };
                if began {
                    unsafe { sys::ATrace_beginSection(name.as_ptr()) };
                }
                Section { began }
            }
            #[cfg(not(all(target_os = "android", feature = "atrace")))]
            {
                let _ = name;
                Section {}
            }
        }
    }

    impl Drop for Section {
        #[inline(always)]
        fn drop(&mut self) {
            #[cfg(all(target_os = "android", feature = "atrace"))]
            if self.began {
                // SAFETY: ends the section this guard began on this thread.
                unsafe { sys::ATrace_endSection() };
            }
        }
    }
}

/// A `&'static CStr` section name built from string literals at compile time.
macro_rules! trace_name {
    ($($part:expr),+ $(,)?) => {{
        const NAME: &::std::ffi::CStr =
            match ::std::ffi::CStr::from_bytes_with_nul(concat!($($part),+, "\0").as_bytes()) {
                Ok(name) => name,
                Err(_) => c"Aether::InvalidTraceName",
            };
        NAME
    }};
}

/// Trace sections for the two halves of one `JNI_OnLoad` registration step:
/// `FindClass` (which loads and links the class on ART) and the
/// `RegisterNatives` pass.
pub(crate) struct RegistrationTrace {
    pub(crate) find_class: &'static std::ffi::CStr,
    pub(crate) register_natives: &'static std::ffi::CStr,
}

/// `RegistrationTrace` for the `JNI_OnLoad` step named by `$step`, emitting
/// `Aether::JNI_OnLoad:<step>:findClass` and `…:registerNatives`.
macro_rules! registration_trace {
    ($step:ident) => {
        RegistrationTrace {
            find_class: trace_name!("Aether::JNI_OnLoad:", stringify!($step), ":findClass"),
            register_natives: trace_name!(
                "Aether::JNI_OnLoad:",
                stringify!($step),
                ":registerNatives"
            ),
        }
    };
}

impl RegistrationTrace {
    /// [`find_optional_class`] inside the `findClass` section.
    pub(crate) fn find_class<'local>(
        &self,
        env: &mut JNIEnv<'local>,
        name: &str,
    ) -> Option<JClass<'local>> {
        let _section = atrace::Section::begin(self.find_class);
        find_optional_class(env, name)
    }

    /// [`register_methods`] inside the `registerNatives` section.
    pub(crate) fn register(
        &self,
        env: &mut JNIEnv,
        class_name: &str,
        class: &JClass,
        methods: &[NativeMethod],
    ) -> Result<(), RegistrationError> {
        let _section = atrace::Section::begin(self.register_natives);
        register_methods(env, class_name, class, methods)
    }

    /// [`register_raw_methods`] inside the `registerNatives` section.
    pub(crate) fn register_raw(
        &self,
        env: &mut JNIEnv,
        class_name: &str,
        class: &JClass,
        methods: &[jni::sys::JNINativeMethod],
    ) -> Result<(), RegistrationError> {
        let _section = atrace::Section::begin(self.register_natives);
        register_raw_methods(env, class_name, class, methods)
    }
}

// =============================================================================
// JNI_OnLoad Explicit Symbol Registration (Do JNI Right!)
// =============================================================================

/// Why a native registration pass failed.
///
/// Carries a rendered message rather than a `jni::errors::Error` because the
/// useful information -- which class, which method, which signature -- is not
/// representable in that enum, and this string is what gets logged before the
/// library refuses to load.
#[derive(Debug)]
pub struct RegistrationError(String);

impl std::fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `find_class` for a class that is permitted not to exist.
///
/// A failed lookup leaves `NoClassDefFoundError` pending, and making any
/// further JNI call with an exception pending is undefined behavior, so the
/// lookup is cleared before returning.
pub(crate) fn find_optional_class<'local>(
    env: &mut JNIEnv<'local>,
    name: &str,
) -> Option<JClass<'local>> {
    match env.find_class(name) {
        Ok(class) => Some(class),
        Err(_) => {
            clear_pending_exception(env);
            None
        }
    }
}

/// Binds `methods` onto `class`, failing with the first one that does not bind.
///
/// The whole table goes to `RegisterNatives` in one call: every call pays for
/// a thread-state transition and a lookup of the class, which on the large
/// generated tables used to add up. `RegisterNatives` reports only that
/// *something* in the batch failed, though, and naming the offending method is
/// the whole value of this pass, so a failed batch is retried one method at a
/// time to find it.
///
/// This used to discard every error. A signature typo therefore produced a
/// silently unbound method that surfaced much later as an
/// `UnsatisfiedLinkError` thrown from inside a composable -- which is how two
/// natives ended up permanently wrapped in `try`/`catch` on the Kotlin side.
pub(crate) fn register_methods(
    env: &mut JNIEnv,
    class_name: &str,
    class: &JClass,
    methods: &[NativeMethod],
) -> Result<(), RegistrationError> {
    let raw: Vec<jni::sys::JNINativeMethod> = methods
        .iter()
        .map(|m| jni::sys::JNINativeMethod {
            name: m.name.as_ptr().cast_mut(),
            signature: m.sig.as_ptr().cast_mut(),
            fnPtr: m.fn_ptr,
        })
        .collect();
    register_raw_methods(env, class_name, class, &raw)
}

/// [`register_methods`] over a prebuilt `JNINativeMethod` table, such as the
/// generated node accessor tables, whose names and signatures are static C
/// strings.
pub(crate) fn register_raw_methods(
    env: &mut JNIEnv,
    class_name: &str,
    class: &JClass,
    methods: &[jni::sys::JNINativeMethod],
) -> Result<(), RegistrationError> {
    let raw_env = env.get_raw();
    // SAFETY: `raw_env` is the live `JNIEnv` of this thread, whose function
    // table outlives it.
    let Some(register_natives) = (unsafe { (**raw_env).RegisterNatives }) else {
        return Err(RegistrationError("JNIEnv has no RegisterNatives".to_string()));
    };
    let Ok(count) = jint::try_from(methods.len()) else {
        return Err(RegistrationError(format!("{class_name}: too many natives to register")));
    };
    // SAFETY: `class` is a live local reference, and every entry of `methods`
    // points at NUL-terminated strings and a function that outlive the call.
    let status = unsafe { register_natives(raw_env, class.as_raw(), methods.as_ptr(), count) };
    if status == jni::sys::JNI_OK {
        return Ok(());
    }
    clear_pending_exception(env);
    for method in methods {
        // SAFETY: as above, for a one-entry table.
        let status = unsafe { register_natives(raw_env, class.as_raw(), method, 1) };
        if status != jni::sys::JNI_OK {
            clear_pending_exception(env);
            // SAFETY: both point at NUL-terminated strings (see above).
            let (name, sig) = unsafe {
                (std::ffi::CStr::from_ptr(method.name), std::ffi::CStr::from_ptr(method.signature))
            };
            return Err(RegistrationError(format!(
                "failed to bind {}.{}{}: RegisterNatives returned {}",
                class_name,
                name.to_string_lossy(),
                sig.to_string_lossy(),
                status,
            )));
        }
    }
    // The batch failed but every method then bound on its own; the class is
    // fully bound either way.
    Ok(())
}

pub(crate) fn register_state_store(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/StateStore";
    let trace = registration_trace!(register_state_store);
    let Some(class) = trace.find_class(env, class_name) else {
        return Err(RegistrationError(format!(
            "class {class_name} not found; its natives would be unbound",
        )));
    };
    let methods = [
        NativeMethod {
            name: "nativeCreate".into(),
            sig: "()J".into(),
            fn_ptr: nativeStateStoreCreate as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreDestroy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetState".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreGetState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetState".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreSetState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAppendStateString".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreAppendStateString as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRemoveState".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreRemoveState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyStateDelta".into(),
            sig: "(J[B)V".into(),
            fn_ptr: nativeStateStoreApplyStateDelta as *mut std::ffi::c_void,
        },
        // Pure parse, no store handle: `(Ljava/lang/String;I)[B`.
        NativeMethod {
            name: "nativeJsonStateUpdates".into(),
            sig: "(Ljava/lang/String;I)[B".into(),
            fn_ptr: nativeJsonStateUpdates as *mut std::ffi::c_void,
        },
        // Gates the poll below. `(J)Z`, and `@CriticalNative` on the
        // Kotlin side, so the signature has to stay primitive-only.
        NativeMethod {
            name: "nativeHasPendingStateChanges".into(),
            sig: "(J)Z".into(),
            fn_ptr: nativeStateStoreHasPendingStateChanges as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePollStateChanges".into(),
            sig: "(J)[B".into(),
            fn_ptr: nativeStateStorePollStateChanges as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterListener".into(),
            sig: "(JLcom/google/aetherux/render/StateStore$StateChangeListener;)V".into(),
            fn_ptr: nativeStateStoreRegisterListener as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeUnregisterListeners".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreUnregisterListeners as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBeginBatch".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreBeginBatch as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCommitBatch".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreCommitBatch as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetRouteTrusted".into(),
            sig: "(JZ)V".into(),
            fn_ptr: nativeStateStoreSetRouteTrusted as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEmitHostEvent".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreEmitHostEvent as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRefuseHostEvents".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreRefuseHostEvents as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBindPersistentStorage".into(),
            sig: "(JJLjava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreBindPersistentStorage as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeActiveStorageNamespace".into(),
            sig: "(J)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreActiveStorageNamespace as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyAuthSnapshotJson".into(),
            sig: "(JLjava/lang/String;J)Z".into(),
            fn_ptr: nativeStateStoreApplyAuthSnapshotJson as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMarkAuthSignedOut".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStoreMarkAuthSignedOut as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePublishNotificationsState".into(),
            sig: "(JLjava/lang/String;Z)V".into(),
            fn_ptr: nativeStateStorePublishNotificationsState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateNotificationTap".into(),
            sig: "(JLjava/lang/String;[Ljava/lang/String;Z)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreEvaluateNotificationTap as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeParseNotificationPayload".into(),
            sig: "(Ljava/lang/String;[Ljava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreParseNotificationPayload as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeInvalidationMatchesResource".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreInvalidationMatchesResource as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMatchedRegisteredResourceIds".into(),
            sig: "(JLjava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreMatchedRegisteredResourceIds as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveRegisteredResourceUrl".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreResolveRegisteredResourceUrl as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisteredResourceIdsToFetchOnMount".into(),
            sig: "(J)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreRegisteredResourceIdsToFetchOnMount as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResourcesToRefetchForChangedKeys".into(),
            sig: "(J[Ljava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreResourcesToRefetchForChangedKeys as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetResourceLoading".into(),
            sig: "(JLjava/lang/String;Z)V".into(),
            fn_ptr: nativeStateStoreSetResourceLoading as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetResourceError".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreSetResourceError as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResourceStaleTimeMs".into(),
            sig: "(JLjava/lang/String;)J".into(),
            fn_ptr: nativeStateStoreResourceStaleTimeMs as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeHydrateEntitySetFromArena".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreHydrateEntitySetFromArena as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeWriteGatedState".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;IZ)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreWriteGatedState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeWriteGatedTypedState".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;ZIZ)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreWriteGatedTypedState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRecordSandboxKey".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeStateStoreRecordSandboxKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetSandboxKeys".into(),
            sig: "(J)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreGetSandboxKeys as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePurgeSandboxState".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeStateStorePurgeSandboxState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResetRouteState".into(),
            sig: "(J)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreResetRouteState as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyServerActionResponse".into(),
            sig: "(JLjava/lang/String;[BLjava/lang/String;Ljava/lang/String;Z)Z".into(),
            fn_ptr: nativeStateStoreApplyServerActionResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyPushMessageJson".into(),
            sig: "(JLjava/lang/String;Z)Z".into(),
            fn_ptr: nativeStateStoreApplyPushMessageJson as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyPushMessagesJson".into(),
            sig: "(J[Ljava/lang/String;Z)Z".into(),
            fn_ptr: nativeStateStoreApplyPushMessagesJson as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyGrpcActionResponse".into(),
            sig: "(JLjava/lang/String;[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreApplyGrpcActionResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyActionResponse".into(),
            sig: "(J[BLjava/lang/String;Ljava/lang/String;Z)[Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreApplyActionResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyResourceResponse".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;[BZ)I".into(),
            fn_ptr: nativeStateStoreApplyResourceResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGatedStateKey".into(),
            sig: "(Ljava/lang/String;ZI)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreGatedStateKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeControlReadKey".into(),
            sig: "(Ljava/lang/String;Z)Ljava/lang/String;".into(),
            fn_ptr: nativeStateStoreControlReadKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetLocaleFormatter".into(),
            sig: "(JLjava/lang/Object;)V".into(),
            fn_ptr: nativeStateStoreSetLocaleFormatter as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBumpLocaleGeneration".into(),
            sig: "(J)J".into(),
            fn_ptr: nativeStateStoreBumpLocaleGeneration as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyEntityPatches".into(),
            sig: "(J[BZ)I".into(),
            fn_ptr: nativeStateStoreApplyEntityPatches as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRollbackEntityMutation".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreRollbackEntityMutation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCommitEntityMutation".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreCommitEntityMutation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRenameEntityMutation".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreRenameEntityMutation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppIsConnectAllowed".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeStateStoreMcpAppIsConnectAllowed as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppDrainGuestRequests".into(),
            sig: "(J)[B".into(),
            fn_ptr: nativeStateStoreMcpAppDrainGuestRequests as *mut std::ffi::c_void,
        },
    ];
    trace.register(env, class_name, &class, &methods)?;
    if let (Ok(jvm), Ok(global_class)) = (env.get_java_vm(), env.new_global_ref(&class)) {
        let _ = STATE_STORE_CLASS.set((jvm, global_class));
    }
    Ok(())
}

pub(crate) fn register_engine_class(
    env: &mut JNIEnv,
    class: &JClass,
) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/AotEngine";
    let methods = [
        NativeMethod {
            name: "nativeCreate".into(),
            sig: "(J)J".into(),
            fn_ptr: nativeEngineCreate as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeEngineDestroy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeUpdateEnvironment".into(),
            sig: "(JLjava/lang/String;DDDLjava/lang/String;)V".into(),
            fn_ptr: nativeEngineUpdateEnvironment as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateScript".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Z[Ljava/lang/String;[B)[B".into(),
            fn_ptr: nativeEngineEvaluateScript as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolvePluginResult".into(),
            sig: "(J[B)V".into(),
            fn_ptr: nativeEngineResolvePluginResult as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolvePluginResultAndFlush".into(),
            sig: "(J[B)[B".into(),
            fn_ptr: nativeEngineResolvePluginResultAndFlush as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetRouter".into(),
            sig: "(J)J".into(),
            fn_ptr: nativeEngineGetRouter as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRunStateDerivation".into(),
            sig: "(JJ)V".into(),
            fn_ptr: nativeEngineRunStateDerivation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRunStateDerivationAndFlush".into(),
            sig: "(JJLjava/lang/String;)[B".into(),
            fn_ptr: nativeEngineRunStateDerivationAndFlush as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRefreshViewport".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeEngineRefreshViewport as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadJsBundle".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeEngineLoadJsBundle as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateScriptModule".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Z)[B".into(),
            fn_ptr: nativeEngineEvaluateScriptModule as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppResolveGuestReply".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeEngineMcpAppResolveGuestReply as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppInvokeGuestTeardown".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeEngineMcpAppInvokeGuestTeardown as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateAst".into(),
            sig: "(J[B[Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeEngineEvaluateAst as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveCommandsRef".into(),
            sig: "(J[B[B)[B".into(),
            fn_ptr: nativeEngineResolveCommandsRef as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateAstInRowScope".into(),
            sig: "(J[B[B)Ljava/lang/String;".into(),
            fn_ptr: nativeEngineEvaluateAstInRowScope as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRowScopeWith".into(),
            sig: "(J[BLjava/lang/String;[B)[B".into(),
            fn_ptr: nativeEngineRowScopeWith as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeForEachRowScopes".into(),
            sig: "(J[B[BLjava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeEngineForEachRowScopes as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEvaluateStateWrites".into(),
            sig: "(J[B[B)[B".into(),
            fn_ptr: nativeEngineEvaluateStateWrites as *mut std::ffi::c_void,
        },
    ];
    register_methods(env, class_name, class, &methods)
}

pub(crate) fn register_router_class(
    env: &mut JNIEnv,
    class: &JClass,
) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/Router";
    let methods = [
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeRouterDestroy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePollNavigationCommands".into(),
            sig: "(J)[B".into(),
            fn_ptr: nativeRouterPollNavigationCommands as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterRoute".into(),
            sig: "(JLjava/lang/String;[B)V".into(),
            fn_ptr: nativeRouterRegisterRoute as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePush".into(),
            // Trailing `I` is the ScreenTransition enum number. This
            // string is not checked against the Rust fn at compile
            // time -- if they disagree the method fails to bind.
            sig: "(JLjava/lang/String;[Ljava/lang/String;I)V".into(),
            fn_ptr: nativeRouterPush as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeReplace".into(),
            // Same shape as nativePush; see the warning there.
            sig: "(JLjava/lang/String;[Ljava/lang/String;I)V".into(),
            fn_ptr: nativeRouterReplace as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePop".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeRouterPop as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeReload".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeRouterReload as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBootstrapNavigation".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeRouterBootstrapNavigation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeHasRoute".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeRouterHasRoute as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSeedRoot".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeRouterSeedRoot as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePushLayout".into(),
            // Path, layout, flat params, ScreenTransition number, replace.
            sig: "(JLjava/lang/String;[B[Ljava/lang/String;IZ)Z".into(),
            fn_ptr: nativeRouterPushLayout as *mut std::ffi::c_void,
        },
    ];
    register_methods(env, class_name, class, &methods)
}

pub(crate) fn register_viewport_state(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/AetherHostState";
    let trace = registration_trace!(register_viewport_state);
    let Some(class) = trace.find_class(env, class_name) else {
        return Err(RegistrationError(format!(
            "class {class_name} not found; its natives would be unbound",
        )));
    };
    let methods = [
        NativeMethod {
            name: "nativeCreate".into(),
            sig: "()J".into(),
            fn_ptr: nativeViewportStateCreate as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeViewportStateDestroy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSnapshotRenderTree".into(),
            sig: "(J)J".into(),
            fn_ptr: nativeViewportStateSnapshotRenderTree as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetNodeProto".into(),
            sig: "(JLjava/lang/String;)[B".into(),
            fn_ptr: nativeViewportStateGetNodeProto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetRouteEnvelope".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeViewportStateGetRouteEnvelope as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetStateStore".into(),
            sig: "(JJ)V".into(),
            fn_ptr: nativeViewportStateSetStateStore as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetNativeAssetScope".into(),
            sig: "(JJ)V".into(),
            fn_ptr: nativeViewportStateSetNativeAssetScope as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplySerializedLayout".into(),
            sig: "([BJJ)V".into(),
            fn_ptr: nativeViewportStateApplySerializedLayout as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLifecyclePass".into(),
            sig: "(JJ)[B".into(),
            fn_ptr: nativeViewportStateLifecyclePass as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLifecycleLeave".into(),
            sig: "(J)[B".into(),
            fn_ptr: nativeViewportStateLifecycleLeave as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLifecycleHasScopes".into(),
            sig: "(J)Z".into(),
            fn_ptr: nativeViewportStateLifecycleHasScopes as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppHasEmbeds".into(),
            sig: "(J)Z".into(),
            fn_ptr: nativeViewportStateMcpAppHasEmbeds as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppEmbeds".into(),
            sig: "(J)[B".into(),
            fn_ptr: nativeViewportStateMcpAppEmbeds as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppUri".into(),
            sig: "(JLjava/lang/String;J)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateMcpAppUri as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppActions".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeViewportStateMcpAppActions as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppResetSession".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateMcpAppResetSession as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppHandleMessage".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)[B"
                .into(),
            fn_ptr: nativeViewportStateMcpAppHandleMessage as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppCompleteToolCall".into(),
            sig: "(JLjava/lang/String;JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                .into(),
            fn_ptr: nativeViewportStateMcpAppCompleteToolCall as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppPendingNotifications".into(),
            sig: "(JLjava/lang/String;JLjava/lang/String;)[B".into(),
            fn_ptr: nativeViewportStateMcpAppPendingNotifications as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppValidateResolution".into(),
            sig: "(Ljava/lang/String;ILjava/lang/String;Z)[B".into(),
            fn_ptr: nativeViewportStateMcpAppValidateResolution as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppResolveRequestUrl".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                .into(),
            fn_ptr: nativeViewportStateMcpAppResolveRequestUrl as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppAccept".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateMcpAppAccept as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppResolveRequestUrlWithAccept".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                .into(),
            fn_ptr: nativeViewportStateMcpAppResolveRequestUrlWithAccept as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppValidateResolutionWithAccept".into(),
            sig: "(Ljava/lang/String;ILjava/lang/String;ZLjava/lang/String;)[B".into(),
            fn_ptr: nativeViewportStateMcpAppValidateResolutionWithAccept as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppCheckConnectUrl".into(),
            sig: "(Ljava/lang/String;[Ljava/lang/String;)Z".into(),
            fn_ptr: nativeViewportStateMcpAppCheckConnectUrl as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppInitGuestStore".into(),
            sig: "(JLjava/lang/String;JJLjava/lang/String;Ljava/lang/String;Z[Ljava/lang/String;)V"
                .into(),
            fn_ptr: nativeViewportStateMcpAppInitGuestStore as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMcpAppSyncGuestStore".into(),
            sig: "(JLjava/lang/String;JJLjava/lang/String;)Z".into(),
            fn_ptr: nativeViewportStateMcpAppSyncGuestStore as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolsHasTools".into(),
            sig: "(J)Z".into(),
            fn_ptr: nativeViewportStateAgentToolsHasTools as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolsCatalog".into(),
            sig: "(JJ)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateAgentToolsCatalog as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolsCatalogEncoded".into(),
            sig: "(JJ)[B".into(),
            fn_ptr: nativeViewportStateAgentToolsCatalogEncoded as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolPrepareInvocation".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;J)[B".into(),
            fn_ptr: nativeViewportStateAgentToolPrepareInvocation as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolEvaluateResult".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;J)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateAgentToolEvaluateResult as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAgentToolSubmission".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;J)[B".into(),
            fn_ptr: nativeViewportStateAgentToolSubmission as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLayoutStreamFrameHeader".into(),
            sig: "([B)J".into(),
            fn_ptr: nativeViewportStateLayoutStreamFrameHeader as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyTreePatches".into(),
            sig: "(J[B)[J".into(),
            fn_ptr: nativeViewportStateApplyTreePatches as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetRootNodeId".into(),
            sig: "(J)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateGetRootNodeId as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetThemeVariable".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateGetThemeVariable as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyDataUpdate".into(),
            sig: "(J[Ljava/lang/String;)[J".into(),
            fn_ptr: nativeViewportStateApplyDataUpdate as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyDataUpdateInto".into(),
            sig: "(J[Ljava/lang/String;[J)I".into(),
            fn_ptr: nativeViewportStateApplyDataUpdateInto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyStateFloatInto".into(),
            sig: "(JLjava/lang/String;D[J)I".into(),
            fn_ptr: nativeViewportStateApplyStateFloatInto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyStateBooleanInto".into(),
            sig: "(JLjava/lang/String;Z[J)I".into(),
            fn_ptr: nativeViewportStateApplyStateBooleanInto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyStateStringInto".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;[J)I".into(),
            fn_ptr: nativeViewportStateApplyStateStringInto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAppendStateStringInto".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;[J)I".into(),
            fn_ptr: nativeViewportStateAppendStateStringInto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeTakeOverflowChangedHandles".into(),
            sig: "()[J".into(),
            fn_ptr: nativeViewportStateTakeOverflowChangedHandles as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyChangedKeys".into(),
            sig: "(J[Ljava/lang/String;)[J".into(),
            fn_ptr: nativeViewportStateApplyChangedKeys as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyColorScheme".into(),
            sig: "(JZ)[J".into(),
            fn_ptr: nativeViewportStateApplyColorScheme as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyContrast".into(),
            sig: "(JZ)[J".into(),
            fn_ptr: nativeViewportStateApplyContrast as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeInheritTextFrom".into(),
            sig: "(JJJ)[J".into(),
            fn_ptr: nativeViewportStateInheritTextFrom as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCanApplyKeysInline".into(),
            sig: "(J[Ljava/lang/String;)Z".into(),
            fn_ptr: nativeViewportStateCanApplyKeysInline as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetRepeaterWindow".into(),
            sig: "(JI)V".into(),
            fn_ptr: nativeViewportStateSetRepeaterWindow as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRepeaterPending".into(),
            sig: "(JJ)I".into(),
            fn_ptr: nativeViewportStateRepeaterPending as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMaterializeRepeater".into(),
            sig: "(JJI)[J".into(),
            fn_ptr: nativeViewportStateMaterializeRepeater as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRevealId".into(),
            sig: "(JLjava/lang/String;I)[J".into(),
            fn_ptr: nativeViewportStateRevealId as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetTitle".into(),
            sig: "(J)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateGetTitle as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetScriptModule".into(),
            sig: "(J)Ljava/lang/String;".into(),
            fn_ptr: nativeViewportStateGetScriptModule as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePreDeriveLayout".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;[BJJ)V".into(),
            fn_ptr: nativePreDeriveLayout as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadPreDerivedLayout".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: nativeLoadPreDerivedLayout as *mut std::ffi::c_void,
        },
    ];
    trace.register(env, class_name, &class, &methods)
}

pub(crate) fn register_layout_cache_class(
    env: &mut JNIEnv,
    class: &JClass,
) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/LayoutCache";
    let methods = [
        NativeMethod {
            name: "nativeCreate".into(),
            sig: "()J".into(),
            fn_ptr: nativeCacheCreate as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: nativeCacheDestroy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeInitialize".into(),
            sig: "(JLjava/lang/Object;JJZZ)V".into(),
            fn_ptr: nativeCacheInitialize as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveAsset".into(),
            sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeCacheResolveAsset as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveRouteMeta".into(),
            sig: "(JLjava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheResolveRouteMeta as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAppPolicy".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheAppPolicy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBasePath".into(),
            sig: "([B)Ljava/lang/String;".into(),
            fn_ptr: nativeCacheBasePath as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeApplyBasePath".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeCacheApplyBasePath as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRouteUrl".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeCacheRouteUrl as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLayoutBasePath".into(),
            sig: "([B)Ljava/lang/String;".into(),
            fn_ptr: nativeCacheLayoutBasePath as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeExternalAccess".into(),
            sig: "(ZZ[Ljava/lang/String;Ljava/lang/String;)I".into(),
            fn_ptr: nativeCacheExternalAccess as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRequiresDevServer".into(),
            sig: "(Z[Ljava/lang/String;Ljava/lang/String;)Z".into(),
            fn_ptr: nativeCacheRequiresDevServer as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAuthPolicy".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheAuthPolicy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeMediaPolicy".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheMediaPolicy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeNotificationsPolicy".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheNotificationsPolicy as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeOfflineQueue".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeCacheOfflineQueue as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAuthAttachment".into(),
            sig: "(ZI[Ljava/lang/String;ILjava/lang/String;Ljava/lang/String;IZ)I".into(),
            fn_ptr: nativeCacheAuthAttachment as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadLayoutByHash".into(),
            sig: "(JLjava/lang/String;)[B".into(),
            fn_ptr: nativeCacheLoadLayoutByHash as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCompleteLayoutResponse".into(),
            sig: "(J[B)[B".into(),
            fn_ptr: nativeCacheCompleteLayoutResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIngestDeltaBundle".into(),
            sig: "([BJ)V".into(),
            fn_ptr: nativeCacheIngestDeltaBundle as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterAsset".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V".into(),
            fn_ptr: nativeCacheRegisterAsset as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeCommitRegistryPromotion".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeCacheCommitRegistryPromotion as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeClearNamespace".into(),
            sig: "(JLjava/lang/String;)V".into(),
            fn_ptr: nativeCacheClearNamespace as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadNativeSeed".into(),
            sig: "(J[B)Z".into(),
            fn_ptr: nativeCacheLoadNativeSeed as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadStyleTable".into(),
            sig: "([B)Z".into(),
            fn_ptr: nativeCacheLoadStyleTable as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeBeginSessionNativeAssets".into(),
            sig: "()J".into(),
            fn_ptr: nativeBeginSessionNativeAssets as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEndSessionNativeAssets".into(),
            sig: "()Z".into(),
            fn_ptr: nativeEndSessionNativeAssets as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeNativeAssetHeaders".into(),
            sig: "()[Ljava/lang/String;".into(),
            fn_ptr: nativeNativeAssetHeaders as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeNativeAssetsToFetch".into(),
            sig: "([B)[Ljava/lang/String;".into(),
            fn_ptr: nativeNativeAssetsToFetch as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIngestFetchedNativeAsset".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;[B)Z".into(),
            fn_ptr: nativeIngestFetchedNativeAsset as *mut std::ffi::c_void,
        },
    ];
    register_methods(env, class_name, class, &methods)
}

// Every native below reads Java strings and arrays through
// `jstring_to_rust_string` / `jbytearray_to_vec`. Those helpers report and
// then *clear* a failure. The `if let Ok(..) = env.get_string(..)` shape they
// replaced silently left the exception pending, and making any further JNI
// call with an exception pending is undefined behavior -- which the next line
// of each of these functions then went on to do.

#[no_mangle]
pub unsafe extern "system" fn nativeLoadTokensBytes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    if bytes.is_null() {
        return 0;
    }
    let vec = jbytearray_to_vec(&mut env, &bytes);
    if vec.is_empty() {
        return 0;
    }
    if let Ok(mut resolver) = crate::token_resolver::GLOBAL_TOKEN_RESOLVER.write() {
        if resolver.load_bytes(&vec).is_ok() {
            return 1;
        }
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn nativeResolveColorTokenKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
) -> jlong {
    if key.is_null() {
        return -1;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    if key_str.is_empty() {
        return -1;
    }
    if let Ok(resolver) = crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(argb) = resolver.resolve_color_by_key(&key_str) {
            return argb as jlong;
        }
    }
    -1
}

/// Resolves a color token for an explicit theme through the core's fallback chain
/// (`token_resolver::aether_resolve_color_for_theme`), or `-1` if the base token is unknown. For
/// host-level colors; node styles arrive baked for the active theme.
#[no_mangle]
pub unsafe extern "system" fn nativeResolveColorForTheme<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
    dark: jboolean,
    high_contrast: jboolean,
) -> jlong {
    if key.is_null() {
        return -1;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    if key_str.is_empty() {
        return -1;
    }
    crate::token_resolver::aether_resolve_color_for_theme(key_str, dark != 0, high_contrast != 0)
}

/// Resolves a dimension token to a `Dp` value, or `-1.0` if unknown.
///
/// This native was declared on the Kotlin side and registered nowhere, so
/// calling it threw `UnsatisfiedLinkError`. `DirectJniBridge` worked around
/// that with a per-call `try`/`catch (_: Throwable)` and a Kotlin-side cache
/// fallback -- an exception throw-and-catch on a hot path, and a `catch` broad
/// enough to hide real failures. The resolver method it needs
/// (`CoreTokenResolver::resolve_dimension_by_key`) already existed.
#[no_mangle]
pub unsafe extern "system" fn nativeResolveDimensionTokenKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
) -> jfloat {
    if key.is_null() {
        return -1.0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    if key_str.is_empty() {
        return -1.0;
    }
    if let Ok(resolver) = crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(dp) = resolver.resolve_dimension_by_key(&key_str) {
            return dp as jfloat;
        }
    }
    -1.0
}

#[no_mangle]
pub unsafe extern "system" fn nativeResolveMaterialTokenKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
) -> jint {
    if key.is_null() {
        return 0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    if key_str.is_empty() {
        return 0;
    }
    crate::token_resolver::aether_resolve_material_token_key(key_str)
}

#[no_mangle]
pub unsafe extern "system" fn nativeResolveStringTokenKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
) -> jstring {
    let resolved = if key.is_null() {
        String::new()
    } else {
        let key_str = jstring_to_rust_string(&mut env, key);
        if key_str.is_empty() {
            String::new()
        } else {
            crate::token_resolver::aether_resolve_string_token_key(key_str)
        }
    };
    env.new_string(&resolved).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// The app's bundled fonts, encoded as `app_fonts::encoded` describes.
#[no_mangle]
pub unsafe extern "system" fn nativeAppFontsEncoded<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    let encoded = crate::app_fonts::encoded();
    env.new_string(&encoded).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// `app_fonts::generation`: advances whenever the app's fonts change.
#[no_mangle]
pub unsafe extern "system" fn nativeAppFontsGeneration<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    crate::app_fonts::generation() as jlong
}

/// Hands FastText the font file of a bundled face (`app_fonts::register_app_font_face`).
#[no_mangle]
pub unsafe extern "system" fn nativeRegisterAppFontFace<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    path: JString<'local>,
    family: JString<'local>,
    weight: jint,
    max_weight: jint,
    italic: jboolean,
) -> jint {
    if path.is_null() || family.is_null() {
        return -1;
    }
    let path_str = jstring_to_rust_string(&mut env, path);
    let family_str = jstring_to_rust_string(&mut env, family);
    if path_str.is_empty() || family_str.is_empty() {
        return -1;
    }
    let run = std::panic::AssertUnwindSafe(|| {
        crate::app_fonts::register_app_font_face(
            &path_str,
            &family_str,
            weight.clamp(1, 1000) as u16,
            max_weight.clamp(0, 1000) as u16,
            italic != 0,
        )
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

/// The Material Symbols name an ICON node's name draws with
/// (`token_resolver::aether_resolve_material_icon`).
#[no_mangle]
pub unsafe extern "system" fn nativeResolveMaterialIcon<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
) -> jstring {
    let resolved = if name.is_null() {
        String::new()
    } else {
        let name_str = jstring_to_rust_string(&mut env, name);
        crate::token_resolver::aether_resolve_material_icon(name_str)
    };
    env.new_string(&resolved).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// An ICON node's name's flags (`token_resolver::aether_icon_flags`).
#[no_mangle]
pub unsafe extern "system" fn nativeIconFlags<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
) -> jint {
    if name.is_null() {
        return 0;
    }
    let name_str = jstring_to_rust_string(&mut env, name);
    crate::token_resolver::aether_icon_flags(name_str)
}

/// The app's Material icon corner style, as an `IconFamily` number.
#[no_mangle]
pub unsafe extern "system" fn nativeResolveIconFamily<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::token_resolver::aether_resolve_icon_family()
}

/// The token resolver's generation: advances on every load and clear, so a
/// host can key theme derivations on it. `0` until the first bundle lands,
/// `-1` if the resolver lock is poisoned.
#[no_mangle]
pub unsafe extern "system" fn nativeTokensGeneration<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    match crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        Ok(resolver) => resolver.generation() as jlong,
        Err(_) => -1,
    }
}

/// Forgets every design token; for tests that need a resolver with nothing in it.
#[no_mangle]
pub unsafe extern "system" fn nativeClearTokens<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Ok(mut resolver) = crate::token_resolver::GLOBAL_TOKEN_RESOLVER.write() {
        resolver.clear();
    }
}

/// Loads serialized `IconBundle` bytes into `GLOBAL_ICON_BUNDLE`.
#[no_mangle]
pub unsafe extern "system" fn nativeLoadIconBundleBytes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    if bytes.is_null() {
        return 0;
    }
    let vec = jbytearray_to_vec(&mut env, &bytes);
    if vec.is_empty() {
        return 0;
    }
    if crate::token_resolver::aether_load_icon_bundle_bytes(vec) {
        1
    } else {
        0
    }
}

/// Clears `GLOBAL_ICON_BUNDLE` (for tests).
#[no_mangle]
pub unsafe extern "system" fn nativeClearIconBundle<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    crate::token_resolver::aether_clear_icon_bundle();
}

/// Generation counter of `GLOBAL_ICON_BUNDLE`.
#[no_mangle]
pub unsafe extern "system" fn nativeIconBundleGeneration<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    crate::token_resolver::aether_icon_bundle_generation() as jlong
}

/// Resolves an `IconGlyph` from `GLOBAL_ICON_BUNDLE` for `(name, fill, weight, platform)`,
/// returning serialized `IconGlyph` bytes or `null` when absent.
#[no_mangle]
pub unsafe extern "system" fn nativeIconGlyph<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    name: JString<'local>,
    fill: jint,
    weight: jint,
    platform: jint,
) -> jbyteArray {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let name_str = jstring_to_rust_string(&mut env, name);
    if name_str.is_empty() {
        return std::ptr::null_mut();
    }
    let bytes = crate::token_resolver::aether_icon_glyph(name_str, fill, weight, platform);
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    bytes_to_jbytearray(&mut env, &bytes)
}

#[no_mangle]
pub unsafe extern "system" fn nativeResolveExperimentRoute<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    base_route: JString<'local>,
    study_id: JString<'local>,
    arm: JString<'local>,
) -> jstring {
    let base = if base_route.is_null() {
        String::new()
    } else {
        jstring_to_rust_string(&mut env, base_route)
    };
    let study =
        if study_id.is_null() { None } else { Some(jstring_to_rust_string(&mut env, study_id)) };
    let arm_val = if arm.is_null() { None } else { Some(jstring_to_rust_string(&mut env, arm)) };
    let res = crate::aether_resolve_experiment_route(base, study, arm_val);
    rust_str_to_jstring(&mut env, &res)
}

/// `Number.prototype.toString()` for Kotlin: the single canonical way a
/// `double` becomes the string we store in state or put on the wire.
///
/// Exists because four producers were spelling this conversion four different
/// ways, and one of them was not merely inconsistent but *wrong*: Kotlin's
/// `if (d % 1.0 == 0.0) d.toLong().toString()` is true for `1e21`, and
/// `Double.toLong()` saturates, so `1e21` was being stored as
/// `"9223372036854775807"`. Sharing the implementation is the only way these
/// stay together; a second hand-written `when` block is how they drifted apart
/// the first time.
///
/// Over JNI rather than uniffi: uniffi is the Swift binding surface, and this
/// is on the Android state-write path, called once per numeric `SET_STATE`.
///
/// Declared `@FastNative` on the Kotlin side, and unlike the 23 methods we
/// demoted, it earns it. `@FastNative` is disqualified by anything that can
/// block -- locks, allocation of shared state, JNI callbacks, long-running
/// work -- because the thread stays in the "running" state and stalls GC
/// suspension for the whole call. This body takes no lock, touches no global,
/// calls back into no Java, and is bounded arithmetic over a single `f64`
/// followed by one string allocation. Same reasoning as
/// `nativeResolveExperimentRoute`.
///
/// # Safety
///
/// Called only by the JVM through the `JNI_OnLoad` registration table.
#[no_mangle]
pub unsafe extern "system" fn nativeJsNumberToString<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    value: jdouble,
) -> jstring {
    // Infallible and panic-free: every path through `js_number_to_string`
    // returns a `String`, which matters because this is `extern "system"` and
    // an unwind here would abort the app.
    let text = crate::ast_evaluator::js_number_to_string(value);
    rust_str_to_jstring(&mut env, &text)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetField<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
    field: JString<'local>,
) -> jstring {
    let k = jstring_to_rust_string(&mut env, key);
    let f = jstring_to_rust_string(&mut env, field);
    let val = crate::entity_arena::aether_entity_get_field(k, f);
    rust_str_to_jstring(&mut env, &val)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaSetField<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
    field: JString<'local>,
    value: JString<'local>,
) {
    let k = jstring_to_rust_string(&mut env, key);
    let f = jstring_to_rust_string(&mut env, field);
    let v = jstring_to_rust_string(&mut env, value);
    crate::entity_arena::aether_entity_set_field(k, f, v);
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaPutProto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
    bytes: JByteArray<'local>,
) {
    let k = jstring_to_rust_string(&mut env, key);
    let vec = jbytearray_to_vec(&mut env, &bytes);
    crate::entity_arena::aether_entity_put_proto(k, vec);
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetProto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
) -> jbyteArray {
    let k = jstring_to_rust_string(&mut env, key);
    let bytes = crate::entity_arena::aether_entity_get_proto(k);
    bytes_to_jbytearray(&mut env, &bytes)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    _key: JString<'local>,
) -> jstring {
    rust_str_to_jstring(&mut env, "")
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetSetItems<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    set_id: JString<'local>,
) -> jobjectArray {
    let sid = jstring_to_rust_string(&mut env, set_id);
    let items = crate::entity_arena::aether_entity_set_get_items(sid);
    let string_class = match env.find_class("java/lang/String") {
        Ok(c) => c,
        Err(e) => {
            report_jni_failure(&mut env, "find_class(java/lang/String)", &e);
            return std::ptr::null_mut();
        }
    };
    let array = match env.new_object_array(items.len() as i32, &string_class, JObject::null()) {
        Ok(a) => a,
        Err(e) => {
            report_jni_failure(&mut env, "new_object_array", &e);
            return std::ptr::null_mut();
        }
    };
    // One `jstring` local per item, none of which used to be released. A set of
    // a few hundred items was a few hundred live local references held until
    // the native returned. `set_object_array_element` stores a copy of the
    // reference into the array, so the local is dead the moment it returns.
    for (idx, item) in items.iter().enumerate() {
        let jstr = match env.new_string(item) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(&mut env, "new_string", &e);
                continue;
            }
        };
        if let Err(e) = env.set_object_array_element(&array, idx as i32, &jstr) {
            report_jni_failure(&mut env, "set_object_array_element", &e);
        }
        if let Err(e) = env.delete_local_ref(jstr) {
            report_jni_failure(&mut env, "delete_local_ref", &e);
        }
    }
    array.into_raw()
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaApplyDelta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    let vec = jbytearray_to_vec(&mut env, &bytes);
    if crate::entity_arena::aether_apply_state_delta_bytes(vec) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaApplyOptimistic<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    rollback_id: JString<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    let rid = jstring_to_rust_string(&mut env, rollback_id);
    let vec = jbytearray_to_vec(&mut env, &bytes);
    if crate::entity_arena::aether_apply_optimistic_mutation(rid, vec) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaCommit<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    rollback_id: JString<'local>,
) -> jboolean {
    let rid = jstring_to_rust_string(&mut env, rollback_id);
    if crate::entity_arena::aether_commit_mutation(rid) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaRollback<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    rollback_id: JString<'local>,
) -> jboolean {
    let rid = jstring_to_rust_string(&mut env, rollback_id);
    if crate::entity_arena::aether_rollback_mutation(rid) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetDirectBuffer<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jobject {
    let ptr = crate::entity_arena::aether_entity_arena_descriptor_ptr();
    let len = crate::entity_arena::aether_entity_arena_descriptor_len();
    if ptr == 0 || len == 0 {
        return std::ptr::null_mut();
    }
    match env.new_direct_byte_buffer(ptr as *mut u8, len as usize) {
        Ok(buf) => buf.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaInit<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    capacity: jni::sys::jint,
) -> jboolean {
    if crate::entity_arena::aether_entity_arena_init(capacity as u32) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetCapacity<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::sys::jint {
    crate::entity_arena::aether_entity_arena_capacity() as jni::sys::jint
}

#[no_mangle]
pub unsafe extern "system" fn nativeEntityArenaGetSlabGeneration<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::sys::jlong {
    crate::entity_arena::aether_entity_arena_slab_generation() as jni::sys::jlong
}

#[no_mangle]
pub unsafe extern "system" fn nativeFormDataJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    flat_pairs: JObjectArray<'local>,
) -> jstring {
    let pairs = jarray_to_pairs(&mut env, &flat_pairs);
    let json = crate::entity_arena::encode_json_string_map(pairs);
    rust_str_to_jstring(&mut env, &json)
}

/// `HTTP <status> <phrase>` for a failed action (`aether_http_error_message`).
#[no_mangle]
pub unsafe extern "system" fn nativeHttpErrorMessage<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    status: jint,
) -> jstring {
    rust_str_to_jstring(&mut env, &crate::aether_http_error_message(status))
}

/// `Network error: <kind>` for a failed action (`aether_network_error_message`).
#[no_mangle]
pub unsafe extern "system" fn nativeNetworkErrorMessage<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    kind: JString<'local>,
) -> jstring {
    let kind = jstring_to_rust_string(&mut env, kind);
    rust_str_to_jstring(&mut env, &crate::aether_network_error_message(kind))
}

#[no_mangle]
pub unsafe extern "system" fn nativePrepareServerActionRequest<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    transport: jint,
    enc_type: jint,
    action: JString<'local>,
    rollback_id: JString<'local>,
    flat_pairs: JObjectArray<'local>,
    out_headers: JObjectArray<'local>,
) -> jbyteArray {
    let action = jstring_to_rust_string(&mut env, action);
    let rollback_id = jstring_to_rust_string(&mut env, rollback_id);
    let pairs = jarray_to_pairs(&mut env, &flat_pairs);
    let changes: Vec<crate::StateChange> =
        pairs.into_iter().map(|(key, value)| crate::StateChange { key, value }).collect();
    let prepared = match crate::aether_prepare_server_action_request_with_encoding(
        transport,
        enc_type,
        action,
        rollback_id,
        changes,
    ) {
        Ok(p) => p,
        Err(e) => {
            log_error!("Aether JNI: nativePrepareServerActionRequest failed: {}", e);
            return std::ptr::null_mut();
        }
    };
    if !out_headers.is_null() {
        for (idx, val) in [(0i32, &prepared.content_type), (1i32, &prepared.accept)] {
            if let Ok(jstr) = env.new_string(val) {
                let _ = env.set_object_array_element(&out_headers, idx, &jstr);
                let _ = env.delete_local_ref(jstr);
            }
        }
        clear_pending_exception(&mut env);
    }
    bytes_to_jbytearray(&mut env, &prepared.body)
}

/// `aether_patch_host_payload`: the typed host-command payload with its
/// evaluated args written in, or null to pass the payload as authored.
#[no_mangle]
pub unsafe extern "system" fn nativePatchHostPayload<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    payload_type: JString<'local>,
    payload: JByteArray<'local>,
    flat_pairs: JObjectArray<'local>,
) -> jbyteArray {
    let payload_type = jstring_to_rust_string(&mut env, payload_type);
    let payload =
        if payload.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &payload) };
    let args = jarray_to_pairs(&mut env, &flat_pairs);
    match crate::proto_wire::patch_host_payload(&payload_type, &payload, &args) {
        Some(patched) => bytes_to_jbytearray(&mut env, &patched),
        None => std::ptr::null_mut(),
    }
}

/// `aether_load_proto_schema_table_bytes`.
#[no_mangle]
pub unsafe extern "system" fn nativeLoadProtoSchemaTable<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    if bytes.is_null() {
        return 0;
    }
    let bytes = jbytearray_to_vec(&mut env, &bytes);
    u8::from(crate::proto_schema::load_table_bytes(&bytes))
}

#[no_mangle]
pub unsafe extern "system" fn nativeEncodeClientLogBatch<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    level: JString<'local>,
    tag: JString<'local>,
    source: JString<'local>,
    message: JString<'local>,
    stack: JString<'local>,
) -> jbyteArray {
    let lvl_str = jstring_to_rust_string(&mut env, level);
    let tag_str = jstring_to_rust_string(&mut env, tag);
    let src_str = jstring_to_rust_string(&mut env, source);
    let msg_str = jstring_to_rust_string(&mut env, message);
    let mut entry = ::layout_rust_proto::ClientLogEntry::new();
    entry.set_level(&lvl_str);
    entry.set_tag(&tag_str);
    entry.set_source(&src_str);
    entry.set_message(&msg_str);
    if !stack.is_null() {
        let stack_str = jstring_to_rust_string(&mut env, stack);
        entry.set_stack(&stack_str);
    }
    let mut batch = ::layout_rust_proto::ClientLogBatch::new();
    batch.entries_mut().push(entry);
    let bytes = batch.serialize().unwrap_or_default();
    bytes_to_jbytearray(&mut env, &bytes)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEncodeSingleStateDelta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    op: jint,
    state_path: JString<'local>,
    string_value: JString<'local>,
) -> jbyteArray {
    let path_str = jstring_to_rust_string(&mut env, state_path);
    let val_str = jstring_to_rust_string(&mut env, string_value);
    let mut delta = ::layout_rust_proto::StateDelta::new();
    let mut delta_op = ::layout_rust_proto::StatePatchOperation::new();
    let op_enum = ::layout_rust_proto::PatchOpType::try_from(op)
        .unwrap_or(::layout_rust_proto::PatchOpType::PatchOpReplace);
    delta_op.set_op(op_enum);
    delta_op.set_state_path(&path_str);
    let mut lit = ::layout_rust_proto::LiteralValue::new();
    lit.set_string_value(&val_str);
    delta_op.set_value(lit);
    delta.operations_mut().push(delta_op);
    let bytes = delta.serialize().unwrap_or_default();
    bytes_to_jbytearray(&mut env, &bytes)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeCanvasCommands<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(list) = <::layout_rust_proto::CanvasCommandList as ::protobuf::Parse>::parse(&bytes)
    else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_canvas_command_list(&mut buf, list.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeNavigationPayload<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(payload) = <::layout_rust_proto::NavigationPayload as ::protobuf::Parse>::parse(&bytes)
    else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_navigation_payload(&mut buf, payload.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeStateDelta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(delta) = <::layout_rust_proto::StateDelta as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_state_delta(&mut buf, delta.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeScriptExecutionResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(resp) =
        <::layout_rust_proto::ScriptExecutionResponse as ::protobuf::Parse>::parse(&bytes)
    else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_script_execution_response(&mut buf, resp.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEncodePluginResult<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    cursor_bytes: JByteArray<'local>,
) -> jbyteArray {
    let bytes = jbytearray_to_vec(&mut env, &cursor_bytes);
    let Some(encoded) =
        crate::jni_node_tree::cursor_codec::encode_plugin_result_from_cursor(&bytes)
    else {
        return bytes_to_jbytearray(&mut env, &[]);
    };
    bytes_to_jbytearray(&mut env, &encoded)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeAction<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(msg) = <::layout_rust_proto::Action as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_action(&mut buf, msg.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeCommand<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(msg) = <::layout_rust_proto::Command as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_command(&mut buf, msg.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodePluginCall<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(msg) = <::layout_rust_proto::PluginCall as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_plugin_call(&mut buf, msg.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeExpr<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(msg) = <::expr_rust_proto::Expr as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_expr(&mut buf, msg.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

#[no_mangle]
pub unsafe extern "system" fn nativeDecodeLiteralValue<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    proto_bytes: JByteArray<'local>,
) -> jbyteArray {
    if proto_bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = jbytearray_to_vec(&mut env, &proto_bytes);
    let Ok(msg) = <::layout_rust_proto::LiteralValue as ::protobuf::Parse>::parse(&bytes) else {
        return std::ptr::null_mut();
    };
    let mut buf = Vec::with_capacity(bytes.len() + 16);
    crate::jni_node_tree::cursor_codec::write_literal_value(&mut buf, msg.as_view());
    bytes_to_jbytearray(&mut env, &buf)
}

pub(crate) fn register_direct_jni_bridge(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/DirectJniBridge";
    let trace = registration_trace!(register_direct_jni_bridge);
    let Some(class) = trace.find_class(env, class_name) else {
        return Err(RegistrationError(format!(
            "class {class_name} not found; its natives would be unbound",
        )));
    };
    let methods = [
        NativeMethod {
            name: "nativeLoadTokensBytes".into(),
            sig: "([B)Z".into(),
            fn_ptr: nativeLoadTokensBytes as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveColorTokenKey".into(),
            sig: "(Ljava/lang/String;)J".into(),
            fn_ptr: nativeResolveColorTokenKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveColorForTheme".into(),
            sig: "(Ljava/lang/String;ZZ)J".into(),
            fn_ptr: nativeResolveColorForTheme as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveDimensionTokenKey".into(),
            sig: "(Ljava/lang/String;)F".into(),
            fn_ptr: nativeResolveDimensionTokenKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveMaterialTokenKey".into(),
            sig: "(Ljava/lang/String;)I".into(),
            fn_ptr: nativeResolveMaterialTokenKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveStringTokenKey".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeResolveStringTokenKey as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveMaterialIcon".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeResolveMaterialIcon as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIconFlags".into(),
            sig: "(Ljava/lang/String;)I".into(),
            fn_ptr: nativeIconFlags as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveIconFamily".into(),
            sig: "()I".into(),
            fn_ptr: nativeResolveIconFamily as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeTokensGeneration".into(),
            sig: "()J".into(),
            fn_ptr: nativeTokensGeneration as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeClearTokens".into(),
            sig: "()V".into(),
            fn_ptr: nativeClearTokens as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadIconBundleBytes".into(),
            sig: "([B)Z".into(),
            fn_ptr: nativeLoadIconBundleBytes as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeClearIconBundle".into(),
            sig: "()V".into(),
            fn_ptr: nativeClearIconBundle as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIconBundleGeneration".into(),
            sig: "()J".into(),
            fn_ptr: nativeIconBundleGeneration as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeIconGlyph".into(),
            sig: "(Ljava/lang/String;III)[B".into(),
            fn_ptr: nativeIconGlyph as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAppFontsEncoded".into(),
            sig: "()Ljava/lang/String;".into(),
            fn_ptr: nativeAppFontsEncoded as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAppFontsGeneration".into(),
            sig: "()J".into(),
            fn_ptr: nativeAppFontsGeneration as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeRegisterAppFontFace".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;IIZ)I".into(),
            fn_ptr: nativeRegisterAppFontFace as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeResolveExperimentRoute".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                .into(),
            fn_ptr: nativeResolveExperimentRoute as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeJsNumberToString".into(),
            sig: "(D)Ljava/lang/String;".into(),
            fn_ptr: nativeJsNumberToString as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeTrimMemory".into(),
            sig: "(I)V".into(),
            fn_ptr: nativeTrimMemory as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeSetScriptingEnabled".into(),
            sig: "(Z)V".into(),
            fn_ptr: nativeSetScriptingEnabled as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeGetMemoryStats".into(),
            sig: "([J)I".into(),
            fn_ptr: nativeGetMemoryStats as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetField".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeEntityArenaGetField as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaSetField".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V".into(),
            fn_ptr: nativeEntityArenaSetField as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaPutProto".into(),
            sig: "(Ljava/lang/String;[B)V".into(),
            fn_ptr: nativeEntityArenaPutProto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetProto".into(),
            sig: "(Ljava/lang/String;)[B".into(),
            fn_ptr: nativeEntityArenaGetProto as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetJson".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeEntityArenaGetJson as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetSetItems".into(),
            sig: "(Ljava/lang/String;)[Ljava/lang/String;".into(),
            fn_ptr: nativeEntityArenaGetSetItems as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaApplyDelta".into(),
            sig: "([B)Z".into(),
            fn_ptr: nativeEntityArenaApplyDelta as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaApplyOptimistic".into(),
            sig: "(Ljava/lang/String;[B)Z".into(),
            fn_ptr: nativeEntityArenaApplyOptimistic as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaCommit".into(),
            sig: "(Ljava/lang/String;)Z".into(),
            fn_ptr: nativeEntityArenaCommit as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaRollback".into(),
            sig: "(Ljava/lang/String;)Z".into(),
            fn_ptr: nativeEntityArenaRollback as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetDirectBuffer".into(),
            sig: "()Ljava/nio/ByteBuffer;".into(),
            fn_ptr: nativeEntityArenaGetDirectBuffer as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaInit".into(),
            sig: "(I)Z".into(),
            fn_ptr: nativeEntityArenaInit as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetCapacity".into(),
            sig: "()I".into(),
            fn_ptr: nativeEntityArenaGetCapacity as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEntityArenaGetSlabGeneration".into(),
            sig: "()J".into(),
            fn_ptr: nativeEntityArenaGetSlabGeneration as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeFormDataJson".into(),
            sig: "([Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeFormDataJson as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeHttpErrorMessage".into(),
            sig: "(I)Ljava/lang/String;".into(),
            fn_ptr: nativeHttpErrorMessage as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeNetworkErrorMessage".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: nativeNetworkErrorMessage as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePrepareServerActionRequest".into(),
            sig: "(IILjava/lang/String;Ljava/lang/String;[Ljava/lang/String;[Ljava/lang/String;)[B"
                .into(),
            fn_ptr: nativePrepareServerActionRequest as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativePatchHostPayload".into(),
            sig: "(Ljava/lang/String;[B[Ljava/lang/String;)[B".into(),
            fn_ptr: nativePatchHostPayload as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeLoadProtoSchemaTable".into(),
            sig: "([B)Z".into(),
            fn_ptr: nativeLoadProtoSchemaTable as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEncodeClientLogBatch".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeEncodeClientLogBatch as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEncodeSingleStateDelta".into(),
            sig: "(ILjava/lang/String;Ljava/lang/String;)[B".into(),
            fn_ptr: nativeEncodeSingleStateDelta as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeCanvasCommands".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeCanvasCommands as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeNavigationPayload".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeNavigationPayload as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeStateDelta".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeStateDelta as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeScriptExecutionResponse".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeScriptExecutionResponse as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeEncodePluginResult".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeEncodePluginResult as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeAction".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeAction as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeCommand".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeCommand as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodePluginCall".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodePluginCall as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeExpr".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeExpr as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeDecodeLiteralValue".into(),
            sig: "([B)[B".into(),
            fn_ptr: nativeDecodeLiteralValue as *mut std::ffi::c_void,
        },
        NativeMethod {
            name: "nativeAbiSelfProbe".into(),
            sig: "(JIF)J".into(),
            fn_ptr: nativeAbiSelfProbe as *mut std::ffi::c_void,
        },
    ];
    trace.register(env, class_name, &class, &methods)
}

#[no_mangle]
pub unsafe extern "system" fn nativeRegisterClass<'local>(
    mut env: JNIEnv<'local>,
    _caller: JClass<'local>,
    class_name_j: JString<'local>,
    target_class: JClass<'local>,
) {
    let class_name = jstring_to_rust_string(&mut env, class_name_j);
    if class_name.is_empty() {
        return;
    }
    let result = match class_name.as_str() {
        "com/google/aetherux/render/AotEngine" => register_engine_class(&mut env, &target_class),
        "com/google/aetherux/render/Router" => register_router_class(&mut env, &target_class),
        "com/google/aetherux/render/LayoutCache" => {
            register_layout_cache_class(&mut env, &target_class)
        }
        _ => Err(RegistrationError(format!(
            "nativeRegisterClass: unknown deferred class {class_name}",
        ))),
    };
    if let Err(e) = result {
        clear_pending_exception(&mut env);
        let msg = e.to_string();
        log_error!("nativeRegisterClass: {}", msg);
        throw_java(&mut env, "java/lang/UnsatisfiedLinkError", &msg);
    }
}

pub(crate) fn register_jni_safe(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    let class_name = "com/google/aetherux/render/JniSafe";
    let trace = registration_trace!(register_jni_safe);
    let Some(class) = trace.find_class(env, class_name) else {
        return Err(RegistrationError(format!(
            "class {class_name} not found; its natives would be unbound",
        )));
    };
    let methods = [NativeMethod {
        name: "nativeRegisterClass".into(),
        sig: "(Ljava/lang/String;Ljava/lang/Class;)V".into(),
        fn_ptr: nativeRegisterClass as *mut std::ffi::c_void,
    }];
    trace.register(env, class_name, &class, &methods)
}

/// Binds a table of `(name, signature, fn_ptr)` entries onto a Java class.
///
/// Shared by the hand-written tree navigation and flat-scene tables, which use
/// the same table shape.
///
/// Unlike the hand-written tables above, a missing class here is reported
/// rather than ignored: every one of these methods is on the render path, so
/// failing to bind them would surface as an `UnsatisfiedLinkError` from inside
/// a composable instead of at load time.
pub(crate) fn register_table(
    env: &mut JNIEnv,
    class_name: &str,
    table: Vec<(&'static str, &'static str, *mut std::ffi::c_void)>,
    trace: RegistrationTrace,
) -> Result<(), RegistrationError> {
    let Some(class) = trace.find_class(env, class_name) else {
        return Err(RegistrationError(format!(
            "class {class_name} not found; its natives would be unbound",
        )));
    };
    let methods: Vec<NativeMethod> = table
        .into_iter()
        .map(|(name, sig, fn_ptr)| NativeMethod { name: name.into(), sig: sig.into(), fn_ptr })
        .collect();
    trace.register(env, class_name, &class, &methods)
}

/// Registers the generated zero-copy node accessors on the `UpbNodeBridgeN`
/// classes.
///
/// The tables come from `jni_node_accessors`, which is generated from
/// `layout.proto`, so this stays correct as fields are added to `UINode`
/// without anyone having to remember to touch this file. They are split over
/// many small classes because ART resolves each registered method with a
/// linear scan of its class, which made one 1,700-method class cost tens of
/// milliseconds of cold start. Each class is one `findClass` and one
/// `registerNatives` section under `Aether::JNI_OnLoad:register_node_accessors`.
pub(crate) fn register_node_accessors(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    let trace = registration_trace!(register_node_accessors);
    for bridge in crate::jni_node_accessors::NODE_ACCESSOR_CLASSES {
        let Some(class) = trace.find_class(env, bridge.class_name) else {
            return Err(RegistrationError(format!(
                "class {} not found; its natives would be unbound",
                bridge.class_name,
            )));
        };
        let methods = (bridge.methods)();
        let result = trace.register_raw(env, bridge.class_name, &class, &methods);
        // Release the class reference now: `JNI_OnLoad` runs in one local
        // frame, and this loop is the one place that adds to it per class.
        let _ = env.delete_local_ref(class);
        result?;
    }
    Ok(())
}

/// Registers the hand-written tree navigation on `UpbTreeBridge`.
pub(crate) fn register_tree_accessors(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    register_table(
        env,
        "com/google/aetherux/render/UpbTreeBridge",
        crate::jni_node_tree::tree_accessor_methods(),
        registration_trace!(register_tree_accessors),
    )
}

/// Registers the flat-canvas scene natives on `FlatSceneBridge`.
pub(crate) fn register_flat_scene_bridge(env: &mut JNIEnv) -> Result<(), RegistrationError> {
    register_table(
        env,
        "com/google/aetherux/render/FlatSceneBridge",
        crate::jni_node_tree::flat_scene_methods(),
        registration_trace!(register_flat_scene_bridge),
    )
}

/// Binds core render-path native method tables at library load time, while
/// deferring auxiliary classes (`AotEngine`, `Router`, `LayoutCache`) to their
/// own class static initializers via `JniSafe.ensureClassRegistered`.
#[no_mangle]
pub unsafe extern "system" fn JNI_OnLoad(
    vm: *mut jni::sys::JavaVM,
    _reserved: *mut std::ffi::c_void,
) -> jint {
    let _onload_section = atrace::Section::begin(c"Aether::JNI_OnLoad");
    // Boa's NaN-boxed values need untagged heap pointers, and tagging has to
    // be off before the first Boa allocation. A build without Boa keeps it on.
    #[cfg(feature = "boa_scripting")]
    {
        let _section = atrace::Section::begin(c"Aether::JNI_OnLoad:heapTagging");
        crate::boa_runtime::disable_android_heap_pointer_tagging_for_nan_boxing();
    }
    let jvm = match unsafe { jni::JavaVM::from_raw(vm) } {
        Ok(v) => v,
        Err(e) => {
            log_error!("JNI_OnLoad: failed to construct JavaVM from raw: {:?}", e);
            return jni::sys::JNI_ERR;
        }
    };

    let mut env = match jvm.get_env() {
        Ok(e) => e,
        Err(e) => {
            log_error!("JNI_OnLoad: failed to get JNIEnv: {:?}", e);
            return jni::sys::JNI_ERR;
        }
    };

    macro_rules! register {
        ($func:ident) => {{
            // Scoped to this step, so the steps are siblings under `Aether::JNI_OnLoad`.
            let _section =
                atrace::Section::begin(trace_name!("Aether::JNI_OnLoad:", stringify!($func)));
            if let Err(e) = $func(&mut env) {
                clear_pending_exception(&mut env);
                log_error!("JNI_OnLoad: {}", e);
                return jni::sys::JNI_ERR;
            }
        }};
    }

    register!(register_jni_safe);
    register!(register_state_store);
    register!(register_viewport_state);
    register!(register_direct_jni_bridge);
    register!(register_node_accessors);
    register!(register_tree_accessors);
    register!(register_flat_scene_bridge);
    register!(register_script_modules);

    jni::sys::JNI_VERSION_1_6
}

/// Bound through `RegisterNatives` in `register_direct_jni_bridge`, not by
/// name mangling. Explicit registration is required for `@FastNative` and
/// `@CriticalNative` methods, and it is also
/// what lets a bad signature fail at library load instead of at first call.
#[no_mangle]
pub unsafe extern "system" fn nativeTrimMemory(_env: JNIEnv, _class: JClass, level: jint) {
    if level > 0 {
        crate::aether_core_trim_memory(level as u32);
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeSetScriptingEnabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    crate::aether_set_scripting_enabled(enabled != 0);
}

/// Fills a caller-owned `long[]` with a memory stats snapshot and returns the
/// number of elements written, or 0 on failure.
///
/// Allocation-free by design. The previous version allocated a fresh
/// `jlongArray` on every call, on the one path whose entire purpose is to be
/// polled -- a metrics reader sampling once a second minted a Java array once a
/// second, all of it garbage by the next sample. The array now belongs to the
/// caller, which reuses one buffer forever, and this function only stores into
/// it.
///
/// Plain native, deliberately, and it must stay that way:
/// `collect_memory_stats` takes `GLOBAL_ENTITY_ARENA.read()`, and the matching
/// write guard is held across proto parses and whole-slab reinitialisation. A
/// `@FastNative` method cannot block, and `@CriticalNative` additionally cannot
/// take a `jlongArray`. The Kotlin declaration carries the same note.
///
/// # Safety
/// Called by the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn nativeGetMemoryStats<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    out: JLongArray<'local>,
) -> jint {
    if out.is_null() {
        throw_java(
            &mut env,
            "java/lang/IllegalArgumentException",
            "getMemoryStats output array cannot be null",
        );
        return 0;
    }

    // Never trust the caller's array to be the size this build expects. The
    // Kotlin constant and the Rust constant are separate declarations that can
    // skew across an incremental install, and a `long[7]` from an older jar
    // would otherwise be written 10 elements deep.
    let capacity = match env.get_array_length(&out) {
        Ok(len) => len as i64,
        Err(e) => {
            report_jni_failure(&mut env, "get_array_length(memory stats)", &e);
            return 0;
        }
    };

    // The bounds check is inside `packed_memory_stats`, which returns the data
    // only when it fits. There is deliberately nothing to write on the failure
    // path, so a short array cannot be partially filled.
    let Some(packed) = crate::packed_memory_stats(capacity) else {
        throw_java(
            &mut env,
            "java/lang/IllegalArgumentException",
            "getMemoryStats output array is too small",
        );
        return 0;
    };

    // The result used to be discarded with `let _ =`, so a failed copy returned
    // an untouched array that read as a plausible row of zeros. A failed write
    // is now a failed call.
    if let Err(e) = env.set_long_array_region(&out, 0, &packed) {
        report_jni_failure(&mut env, "set_long_array_region(memory stats)", &e);
        return 0;
    }

    packed.len() as jint
}

critical_fn! {
    /// Load-time ABI self-probe verifying register passing across `@CriticalNative`
    /// on both ART (`target_os = "android"`, no JNIEnv/jclass) and host JVMs.
    fn nativeAbiSelfProbe(magic_a: jlong, magic_b: jint, magic_c: jfloat) -> jlong {
        let c_bits = magic_c.to_bits() as i64;
        magic_a ^ (magic_b as i64) ^ c_bits
    }
}
