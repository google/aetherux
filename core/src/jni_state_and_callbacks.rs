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

//! `StateStore` JNI bindings and JVM callback bridges (`JniStorageProvider`,
//! `JniStateChangeListener`, `JniLocaleFormatter`).

use super::*;

// =============================================================================
// StateStore JNI Implementations
// =============================================================================
//
// On native tiers throughout this file:
//
//   * `@CriticalNative` -- no `JNIEnv`, no `jclass`, and the thread never transitions out of native
//     state. Calling *any* JNI function from one is undefined behavior, and the GC cannot make
//     progress for the duration. Reserved here for pure, bounded, non-allocating, lock-free reads.
//   * `@FastNative` -- has a `JNIEnv` but still blocks the GC until it returns. For short, bounded
//     work that may touch JNI.
//   * plain -- everything else: anything that can allocate without bound, take a contended lock,
//     run the script engine, or call back into Java.
//
// `nativeCommitBatch` and `nativeSetState` used to be in the first category
// while transitively invoking a Java listener through `CallVoidMethod`. That
// is the single worst thing you can do at this boundary, so both are now plain
// natives. The genuinely hot path -- the generated field accessors and
// `jni_node_tree` navigation -- is unaffected and stays critical.

/// Allocates a `StateStore` and returns its handle, or 0 if the table is full.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreCreate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    let store = StateStore::new();
    store.enable_default_jni_locale_formatter();
    STATE_STORE_HANDLES.insert(std::sync::Arc::new(store))
}

/// Releases the handle. Idempotent, so a double `close()` is harmless.
///
/// Dropping the store drops its registered listeners, and dropping a
/// `JniStateChangeListener` calls `DeleteGlobalRef`. That is a JNI call, which
/// is why this cannot be a critical native.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    if let Some(store) = STATE_STORE_HANDLES.remove(handle) {
        let heavy = store.take_heavy_resources_for_drop();
        drop(store);
        defer_viewport_drop(heavy);
    }
}

critical_fn!(
    /// Flips the batching flag. A single atomic store, so this stays critical.
    fn nativeStateStoreBeginBatch(handle: jlong) {
        STATE_STORE_HANDLES.with(handle, |store| store.begin_batch());
    }
);

/// Commits a batch, which notifies every registered listener.
///
/// Reaches Java through `JniStateChangeListener::on_state_changed`, so it is a
/// plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreCommitBatch<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    STATE_STORE_HANDLES.with(handle, |store| store.commit_batch());
}

/// Records the trust of the route rendering from this store, which decides
/// whether expression reads of `storage.` / `session.` keys resolve inside
/// `sandbox.` (`StateStore::set_route_trusted`). One atomic store.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreSetRouteTrusted<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    trusted: jboolean,
) {
    STATE_STORE_HANDLES.with(handle, |store| store.set_route_trusted(trusted != 0));
}

/// Holds a host event for the screen's script (`StateStore::emit_host_event`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreEmitHostEvent<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    event_type: JString<'local>,
    payload_json: JString<'local>,
) -> jboolean {
    let event_type = jstring_to_rust_string(&mut env, event_type);
    let payload_json = jstring_to_rust_string(&mut env, payload_json);
    let held = STATE_STORE_HANDLES
        .with(handle, |store| store.emit_host_event(event_type, payload_json))
        .unwrap_or(false);
    jboolean::from(held)
}

/// Refuses host events on a store that belongs to another origin's session
/// (`StateStore::refuse_host_events`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRefuseHostEvents<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    STATE_STORE_HANDLES.with(handle, |store| store.refuse_host_events());
}

/// Binds (or clears when `cache_handle == 0` or `namespace` is empty) the
/// SQLite `LayoutCache` namespace that backs `storage.*` keys on `handle`.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreBindPersistentStorage<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    cache_handle: jlong,
    namespace: JString<'local>,
) {
    let ns = jstring_to_rust_string(&mut env, namespace);
    let cache = if cache_handle != 0 { LAYOUT_CACHE_HANDLES.get(cache_handle) } else { None };
    STATE_STORE_HANDLES.with(handle, |store| {
        store.bind_persistent_storage(cache, ns);
    });
}

/// Returns the active persistent `storage.*` namespace on `handle`
/// (`"default"` when signed out, `"account:<id>"` when signed in).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreActiveStorageNamespace<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jstring {
    let ns = STATE_STORE_HANDLES
        .with(handle, |store| store.active_storage_namespace())
        .unwrap_or_else(|| "default".to_string());
    match env.new_string(&ns) {
        Ok(s) => s.into_raw(),
        Err(e) => {
            report_jni_failure(&mut env, "new_string(active_storage_namespace)", &e);
            std::ptr::null_mut()
        }
    }
}

/// Applies an `AuthSnapshot` JSON payload to `sys.auth.*` (`STATE_SEMANTICS.md` §22).
/// When the effective signed-in account changes, atomically clears account-scoped
/// state and re-keys `storage.*` to `account:<id>` (or `"default"` when signed out).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyAuthSnapshotJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    snapshot_json: JString<'local>,
    cache_handle: jlong,
) -> jboolean {
    let json_str = jstring_to_rust_string(&mut env, snapshot_json);
    let cache = if cache_handle != 0 { LAYOUT_CACHE_HANDLES.get(cache_handle) } else { None };
    let changed = STATE_STORE_HANDLES
        .with(handle, |store| store.apply_auth_snapshot_json(json_str, cache))
        .unwrap_or(false);
    jboolean::from(changed)
}

/// Marks `sys.auth.status` as `"signed_out"` and `sys.auth.account` as `null`
/// after a 401 refresh failure (`STATE_SEMANTICS.md` §22 Rule 3).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreMarkAuthSignedOut<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    STATE_STORE_HANDLES.with(handle, |store| {
        store.mark_auth_signed_out();
    });
}

/// Publishes `sys.notifications.permission` and `sys.notifications.registered`
/// (`STATE_SEMANTICS.md` §25).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStorePublishNotificationsState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    permission: JString<'local>,
    registered: jboolean,
) {
    let perm_str = jstring_to_rust_string(&mut env, permission);
    STATE_STORE_HANDLES.with(handle, |store| {
        store.publish_notifications_state_values(perm_str, registered != 0);
    });
}

/// Evaluates a push notification tap against `allowed_routes` and this store's
/// duplicate-tap deduper (`STATE_SEMANTICS.md` §25 rule 3), returning
/// `[decision, id, route, full_route, params_json, channel, title, body]`.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreEvaluateNotificationTap<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    payload_json: JString<'local>,
    allowed_routes: JObjectArray<'local>,
    cold_start: jboolean,
) -> jobjectArray {
    let payload_str = jstring_to_rust_string(&mut env, payload_json);
    let routes = jarray_to_strings(&mut env, &allowed_routes);
    let fields = STATE_STORE_HANDLES
        .with(handle, |store| {
            store.evaluate_notification_tap(payload_str, routes, cold_start != 0).into_fields()
        })
        .unwrap_or_default();
    rust_strings_to_jobject_array(&mut env, &fields)
}

/// Stateless push payload parser and route validator (`aetherux_parse_notification_payload_json`),
/// returning `[decision, id, route, full_route, params_json, channel, title, body]`.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreParseNotificationPayload<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    payload_json: JString<'local>,
    allowed_routes: JObjectArray<'local>,
) -> jobjectArray {
    let payload_str = jstring_to_rust_string(&mut env, payload_json);
    let routes = jarray_to_strings(&mut env, &allowed_routes);
    let fields = crate::aetherux_parse_notification_payload_json(payload_str, routes).into_fields();
    rust_strings_to_jobject_array(&mut env, &fields)
}

/// Whether a cache invalidation pattern covers a resource
/// (`StateStore::invalidation_matches_resource`). Reaches no Java.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreInvalidationMatchesResource<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    pattern: JString<'local>,
    resource_id: JString<'local>,
) -> jboolean {
    let pattern = jstring_to_rust_string(&mut env, pattern);
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    let matches = STATE_STORE_HANDLES
        .with(handle, |store| store.invalidation_matches_resource(pattern, resource_id))
        .unwrap_or(false);
    jboolean::from(matches)
}

/// Registered `Resource` IDs on the mounted screen covered by `pattern`
/// (`StateStore::matched_registered_resource_ids`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreMatchedRegisteredResourceIds<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    pattern: JString<'local>,
) -> jobjectArray {
    let pattern = jstring_to_rust_string(&mut env, pattern);
    let items = STATE_STORE_HANDLES
        .with(handle, |store| store.matched_registered_resource_ids(pattern))
        .unwrap_or_default();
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
    for (idx, item) in items.iter().enumerate() {
        let jstr = match env.new_string(item) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(&mut env, "new_string(resource_id)", &e);
                return std::ptr::null_mut();
            }
        };
        if let Err(e) = env.set_object_array_element(&array, idx as i32, jstr) {
            report_jni_failure(&mut env, "set_object_array_element", &e);
            return std::ptr::null_mut();
        }
    }
    array.into_raw()
}

/// Resolves the effective request URL of a registered `Resource`
/// (`StateStore::resolve_registered_resource_url`), or null when unknown/disabled.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreResolveRegisteredResourceUrl<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
) -> jobject {
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    let url = STATE_STORE_HANDLES
        .with(handle, |store| store.resolve_registered_resource_url(resource_id))
        .flatten();
    match url {
        Some(v) => rust_str_to_jstring(&mut env, &v) as jobject,
        None => std::ptr::null_mut(),
    }
}

fn rust_strings_to_jobject_array<'local>(
    env: &mut JNIEnv<'local>,
    items: &[String],
) -> jobjectArray {
    let string_class = match env.find_class("java/lang/String") {
        Ok(c) => c,
        Err(e) => {
            report_jni_failure(env, "find_class(java/lang/String)", &e);
            return std::ptr::null_mut();
        }
    };
    let array = match env.new_object_array(items.len() as i32, &string_class, JObject::null()) {
        Ok(a) => a,
        Err(e) => {
            report_jni_failure(env, "new_object_array", &e);
            return std::ptr::null_mut();
        }
    };
    for (idx, item) in items.iter().enumerate() {
        let jstr = match env.new_string(item) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(env, "new_string(resource_id)", &e);
                return std::ptr::null_mut();
            }
        };
        if let Err(e) = env.set_object_array_element(&array, idx as i32, jstr) {
            report_jni_failure(env, "set_object_array_element", &e);
            return std::ptr::null_mut();
        }
    }
    array.into_raw()
}

/// Registered `Resource` IDs on the mounted screen that should be fetched on mount
/// (`StateStore::registered_resource_ids_to_fetch_on_mount`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRegisteredResourceIdsToFetchOnMount<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jobjectArray {
    let items = STATE_STORE_HANDLES
        .with(handle, |store| store.registered_resource_ids_to_fetch_on_mount())
        .unwrap_or_default();
    rust_strings_to_jobject_array(&mut env, &items)
}

/// Registered `Resource` IDs whose reactive URL or `enabled_expr` changed for
/// `changed_keys` (`StateStore::resources_to_refetch_for_changed_keys`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreResourcesToRefetchForChangedKeys<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    changed_keys: JObjectArray<'local>,
) -> jobjectArray {
    let keys = jarray_to_strings(&mut env, &changed_keys);
    let items = STATE_STORE_HANDLES
        .with(handle, |store| store.resources_to_refetch_for_changed_keys(keys))
        .unwrap_or_default();
    rust_strings_to_jobject_array(&mut env, &items)
}

/// Updates `resource.<id>.status` and `ResourceSpec.loading_key`
/// (`StateStore::set_resource_loading`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreSetResourceLoading<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
    is_loading: jboolean,
) {
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    STATE_STORE_HANDLES.with(handle, |store| {
        store.set_resource_loading(resource_id, is_loading != 0);
    });
}

/// Updates `resource.<id>.status`, `resource.<id>.error`, `ResourceSpec.loading_key`,
/// and `ResourceSpec.error_key` (`StateStore::set_resource_error`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreSetResourceError<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
    error_message: JString<'local>,
) {
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    let error_message = jstring_to_rust_string(&mut env, error_message);
    STATE_STORE_HANDLES.with(handle, |store| {
        store.set_resource_error(resource_id, error_message);
    });
}

/// `ResourceSpec.stale_time_ms` of a registered resource (`StateStore::resource_stale_time_ms`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreResourceStaleTimeMs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
) -> jlong {
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    STATE_STORE_HANDLES
        .with(handle, |store| store.resource_stale_time_ms(resource_id))
        .map(|ms| i64::try_from(ms).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Paints an entity-set resource from the global arena when it already holds
/// the set (`StateStore::hydrate_entity_set_from_arena`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreHydrateEntitySetFromArena<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
) -> jboolean {
    let resource_id = jstring_to_rust_string(&mut env, resource_id);
    let hydrated = STATE_STORE_HANDLES
        .with(handle, |store| store.hydrate_entity_set_from_arena(resource_id))
        .unwrap_or(false);
    u8::from(hydrated)
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreGetState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
) -> jobject {
    let key_str = jstring_to_rust_string(&mut env, key);
    let value = STATE_STORE_HANDLES.with(handle, |store| store.get_state(key_str));
    match value {
        Some(Some(val)) => rust_str_to_jstring(&mut env, &val) as jobject,
        // Either the handle is stale or the key is absent. Both are "no value",
        // and null is what the Kotlin signature already declares.
        _ => std::ptr::null_mut(),
    }
}

/// Writes a state key, which notifies every registered listener.
///
/// Reaches Java, so it is a plain native (see the tier note above).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreSetState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: JString<'local>,
) {
    let key_str = jstring_to_rust_string(&mut env, key);
    let val_str = jstring_to_rust_string(&mut env, value);
    STATE_STORE_HANDLES.with(handle, |store| store.set_state(key_str, val_str));
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreAppendStateString<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    chunk: JString<'local>,
) {
    if key.is_null() || chunk.is_null() {
        return;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let chunk_str = jstring_to_rust_string(&mut env, chunk);
    if chunk_str.is_empty() {
        return;
    }
    STATE_STORE_HANDLES.with(handle, |store| store.append_state_string(key_str, chunk_str));
}

/// Removes `key` from the store, notifying listeners and clearing any
/// on-device synced experiment entry under `key`.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRemoveState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
) {
    if key.is_null() {
        return;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    STATE_STORE_HANDLES.with(handle, |store| store.remove_state(key_str));
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreWriteGatedState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: JString<'local>,
    source: jint,
    is_trusted: jboolean,
) -> jstring {
    if key.is_null() {
        return std::ptr::null_mut();
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let val_str =
        if value.is_null() { String::new() } else { jstring_to_rust_string(&mut env, value) };
    let effective = STATE_STORE_HANDLES.with(handle, |store| {
        store.write_gated_state(
            key_str,
            val_str,
            crate::StateWriteSource::from_i32(source),
            is_trusted != 0,
        )
    });
    match effective {
        Some(Some(eff)) => rust_str_to_jstring(&mut env, &eff),
        _ => std::ptr::null_mut(),
    }
}

/// `StateStore.writeGatedTypedState`: [`crate::StateStore::write_gated_typed_state`].
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreWriteGatedTypedState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: JString<'local>,
    as_json: jboolean,
    source: jint,
    is_trusted: jboolean,
) -> jstring {
    if key.is_null() {
        return std::ptr::null_mut();
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let val_str =
        if value.is_null() { String::new() } else { jstring_to_rust_string(&mut env, value) };
    let effective = STATE_STORE_HANDLES.with(handle, |store| {
        store.write_gated_typed_state(
            key_str,
            val_str,
            as_json != 0,
            crate::StateWriteSource::from_i32(source),
            is_trusted != 0,
        )
    });
    match effective {
        Some(Some(eff)) => rust_str_to_jstring(&mut env, &eff),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRecordSandboxKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
) {
    if key.is_null() {
        return;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    STATE_STORE_HANDLES.with(handle, |store| store.record_sandbox_key(key_str));
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreGetSandboxKeys<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jobjectArray {
    let items =
        STATE_STORE_HANDLES.with(handle, |store| store.get_sandbox_keys()).unwrap_or_default();
    string_vec_to_jarray(&mut env, &items)
}

/// `StateStore::reset_route_state`: the removed keys.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreResetRouteState<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jobjectArray {
    let items =
        STATE_STORE_HANDLES.with(handle, |store| store.reset_route_state()).unwrap_or_default();
    string_vec_to_jarray(&mut env, &items)
}

/// `items` as a `String[]`, or null when the array cannot be created.
fn string_vec_to_jarray(env: &mut JNIEnv<'_>, items: &[String]) -> jobjectArray {
    let string_class = match env.find_class("java/lang/String") {
        Ok(c) => c,
        Err(e) => {
            report_jni_failure(env, "find_class(java/lang/String)", &e);
            return std::ptr::null_mut();
        }
    };
    let array = match env.new_object_array(items.len() as i32, &string_class, JObject::null()) {
        Ok(a) => a,
        Err(e) => {
            report_jni_failure(env, "new_object_array", &e);
            return std::ptr::null_mut();
        }
    };
    for (idx, item) in items.iter().enumerate() {
        let jstr = match env.new_string(item) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(env, "new_string", &e);
                continue;
            }
        };
        if let Err(e) = env.set_object_array_element(&array, idx as i32, &jstr) {
            report_jni_failure(env, "set_object_array_element", &e);
        }
        if let Err(e) = env.delete_local_ref(jstr) {
            report_jni_failure(env, "delete_local_ref", &e);
        }
    }
    array.into_raw()
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStorePurgeSandboxState<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    STATE_STORE_HANDLES.with(handle, |store| store.purge_sandbox_state());
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyServerActionResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    content_type: JString<'local>,
    body: JByteArray<'local>,
    target_key: JString<'local>,
    target_binding: JString<'local>,
    is_trusted: jboolean,
) -> jboolean {
    if body.is_null() {
        return 0;
    }
    let ct = if content_type.is_null() {
        None
    } else {
        Some(jstring_to_rust_string(&mut env, content_type))
    };
    let body_vec = jbytearray_to_vec(&mut env, &body);
    let tk = if target_key.is_null() {
        None
    } else {
        Some(jstring_to_rust_string(&mut env, target_key))
    };
    let tb = if target_binding.is_null() {
        None
    } else {
        Some(jstring_to_rust_string(&mut env, target_binding))
    };
    let res = STATE_STORE_HANDLES.with(handle, |store| {
        store.apply_server_action_response(ct, body_vec, tk, tb, is_trusted != 0)
    });
    match res {
        Some(Ok(_)) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyPushMessageJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    body: JString<'local>,
    is_trusted: jboolean,
) -> jboolean {
    if body.is_null() {
        return 0;
    }
    let body_str = jstring_to_rust_string(&mut env, body);
    let res = STATE_STORE_HANDLES
        .with(handle, |store| store.apply_push_message_json(body_str, is_trusted != 0));
    match res {
        Some(Ok(_)) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyPushMessagesJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    bodies: JObjectArray<'local>,
    is_trusted: jboolean,
) -> jboolean {
    if bodies.is_null() {
        return 0;
    }
    let Some(body_list) =
        with_local_frame(&mut env, 16, None, |env| Some(jarray_to_strings(env, &bodies)))
    else {
        return 0;
    };
    let res = STATE_STORE_HANDLES
        .with(handle, |store| store.apply_push_messages_json(body_list, is_trusted != 0));
    match res {
        Some(Ok(_)) => 1,
        _ => 0,
    }
}

pub(crate) fn optional_jstring(env: &mut JNIEnv, value: JString) -> Option<String> {
    if value.is_null() {
        None
    } else {
        Some(jstring_to_rust_string(env, value))
    }
}

/// Packs a gRPC action outcome for Kotlin as
/// `[grpcStatus, grpcMessage, resultText, effectiveTargetBinding]` (the last
/// element null when no binding was written). A body that could not be decoded
/// at all is reported as `INTERNAL` with the decode error as its message, so
/// the client takes the same error path as any other failed call.
pub(crate) fn action_outcome_to_jarray(
    env: &mut JNIEnv,
    res: Option<Result<crate::ActionResponseOutcome, crate::AetherError>>,
) -> jobjectArray {
    let items: [Option<String>; 4] = match res {
        None => return std::ptr::null_mut(),
        Some(Ok(o)) => [
            Some(o.grpc_status.to_string()),
            Some(o.grpc_message),
            Some(o.result_text),
            o.effective_target_binding,
        ],
        Some(Err(e)) => [
            Some(crate::entity_arena::GRPC_STATUS_INTERNAL.to_string()),
            Some(e.to_string()),
            Some(String::new()),
            None,
        ],
    };
    optional_strings_to_jarray(env, &items)
}

/// A Java `String[]` of `items`, with `None` as a null element.
pub(crate) fn optional_strings_to_jarray(
    env: &mut JNIEnv,
    items: &[Option<String>],
) -> jobjectArray {
    let string_class = match env.find_class("java/lang/String") {
        Ok(c) => c,
        Err(e) => {
            report_jni_failure(env, "find_class(java/lang/String)", &e);
            return std::ptr::null_mut();
        }
    };
    let array = match env.new_object_array(items.len() as i32, &string_class, JObject::null()) {
        Ok(a) => a,
        Err(e) => {
            report_jni_failure(env, "new_object_array", &e);
            return std::ptr::null_mut();
        }
    };
    for (idx, item) in items.iter().enumerate() {
        let Some(item) = item else { continue };
        let jstr = match env.new_string(item) {
            Ok(s) => s,
            Err(e) => {
                report_jni_failure(env, "new_string", &e);
                continue;
            }
        };
        if let Err(e) = env.set_object_array_element(&array, idx as i32, &jstr) {
            report_jni_failure(env, "set_object_array_element", &e);
        }
        if let Err(e) = env.delete_local_ref(jstr) {
            report_jni_failure(env, "delete_local_ref", &e);
        }
    }
    array.into_raw()
}

/// Applies a gRPC / gRPC-Web server-action response body (length-prefixed
/// frames). `grpc_status` / `grpc_message` are the response headers, or null
/// when the status travels in the body's trailer frame. See
/// `action_outcome_to_jarray` for the result.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn nativeStateStoreApplyGrpcActionResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    content_type: JString<'local>,
    body: JByteArray<'local>,
    grpc_status: JString<'local>,
    grpc_message: JString<'local>,
    target_key: JString<'local>,
    target_binding: JString<'local>,
    is_trusted: jboolean,
) -> jobjectArray {
    let ct = optional_jstring(&mut env, content_type);
    let body_vec = if body.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &body) };
    let status = optional_jstring(&mut env, grpc_status);
    let message = optional_jstring(&mut env, grpc_message);
    let tk = optional_jstring(&mut env, target_key);
    let tb = optional_jstring(&mut env, target_binding);
    let res = STATE_STORE_HANDLES.with(handle, |store| {
        store.apply_grpc_action_response(ct, body_vec, status, message, tk, tb, is_trusted != 0)
    });
    action_outcome_to_jarray(&mut env, res)
}

/// Applies one unframed `ActionResponse` message, as a host-provided gRPC
/// channel returns it. See `action_outcome_to_jarray` for the result.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyActionResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    message: JByteArray<'local>,
    target_key: JString<'local>,
    target_binding: JString<'local>,
    is_trusted: jboolean,
) -> jobjectArray {
    let message_vec =
        if message.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &message) };
    let tk = optional_jstring(&mut env, target_key);
    let tb = optional_jstring(&mut env, target_binding);
    let res = STATE_STORE_HANDLES
        .with(handle, |store| store.apply_action_response(message_vec, tk, tb, is_trusted != 0));
    action_outcome_to_jarray(&mut env, res)
}

/// Returns `1` when the response was applied and may be replayed from the
/// resource cache (as raw bytes, through this same entry point), `0` when it
/// was applied but must not be replayed, and `-1` when it could not be decoded.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyResourceResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    resource_id: JString<'local>,
    content_type: JString<'local>,
    body: JByteArray<'local>,
    is_trusted: jboolean,
) -> jint {
    if resource_id.is_null() || body.is_null() {
        return -1;
    }
    let rid = jstring_to_rust_string(&mut env, resource_id);
    let ct = if content_type.is_null() {
        None
    } else {
        Some(jstring_to_rust_string(&mut env, content_type))
    };
    let body_vec = jbytearray_to_vec(&mut env, &body);
    let res = STATE_STORE_HANDLES
        .with(handle, |store| store.apply_resource_response(rid, ct, body_vec, is_trusted != 0));
    match res {
        Some(Ok(true)) => 1,
        Some(Ok(false)) => 0,
        _ => -1,
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreGatedStateKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    raw_key: JString<'local>,
    is_trusted: jboolean,
    source: jint,
) -> jstring {
    if raw_key.is_null() {
        return std::ptr::null_mut();
    }
    let key_str = jstring_to_rust_string(&mut env, raw_key);
    match crate::aether_gated_state_key(
        key_str,
        is_trusted != 0,
        crate::StateWriteSource::from_i32(source),
    ) {
        Some(eff) => rust_str_to_jstring(&mut env, &eff),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreControlReadKey<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    raw_key: JString<'local>,
    is_trusted: jboolean,
) -> jstring {
    if raw_key.is_null() {
        return rust_str_to_jstring(&mut env, "");
    }
    let key_str = jstring_to_rust_string(&mut env, raw_key);
    let eff = crate::aether_control_read_key(key_str, is_trusted != 0);
    rust_str_to_jstring(&mut env, &eff)
}

/// Applies a serialized `StateDelta` to the store.
///
/// This was declared and called from `StateStore.kt` but never implemented or
/// registered, so `applyStateDelta()` threw `UnsatisfiedLinkError` on every
/// call. Notifies listeners, so it is a plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyStateDelta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    delta_bytes: JByteArray<'local>,
) {
    let bytes = jbytearray_to_vec(&mut env, &delta_bytes);
    if bytes.is_empty() {
        return;
    }
    let delta = match <::layout_rust_proto::StateDelta as ::protobuf::Parse>::parse(&bytes) {
        Ok(d) => d,
        Err(e) => {
            log_error!("Aether JNI: nativeApplyStateDelta could not parse StateDelta: {:?}", e);
            return;
        }
    };
    let delta_arc = std::sync::Arc::new(delta);
    STATE_STORE_HANDLES.with(handle, |store| {
        store.apply_state_delta_arc_internal(&delta_arc, None, true);
    });
}

/// Parses a JSON body into the flat state writes it names, without applying
/// them.
///
/// The Android SDK carries no JSON parser of its own, so the body is handed
/// here, where `serde_json` already lives and where iOS reads the same bodies
/// (`aether_json_state_updates`), and the result goes back as a serialized
/// `StateDelta` of `REPLACE` ops -- the shape Kotlin already decodes for
/// `nativePollStateChanges` and for protobuf resource responses, so JSON and
/// protobuf bodies share one application path. Kotlin pushes every op
/// through its route-trust gate before writing; nothing is written here, which
/// is the whole point of not applying the body natively.
///
/// `envelope` selects the mapping: `0` is a server-action response body,
/// `1` a `/_aether/api/v1/subscribe` event payload, `2` a bare object merged
/// key by key (`JsonStateEnvelope` in `lib.rs`, mirrored by
/// `StateStore.JsonStateEnvelope` in Kotlin). Returns null, not an empty
/// array, when the body is not JSON the envelope accepts, so the caller can
/// tell a malformed payload from one carrying no state.
#[no_mangle]
pub unsafe extern "system" fn nativeJsonStateUpdates<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    body: JString<'local>,
    envelope: jint,
) -> jbyteArray {
    let body_str = jstring_to_rust_string(&mut env, body);
    let parsed = match envelope {
        0 => crate::entity_arena::json_response_state_updates(&body_str),
        1 => crate::entity_arena::push_message_state_updates(&body_str),
        2 => crate::entity_arena::flat_object_state_updates(&body_str),
        other => Err(format!("unknown JSON state envelope {other}")),
    };
    match parsed {
        Ok(updates) => bytes_to_jbytearray(&mut env, &state_delta_bytes(updates)),
        Err(e) => {
            log_error!("Aether JNI: nativeJsonStateUpdates: {}", e);
            std::ptr::null_mut()
        }
    }
}

/// Serializes `(key, value)` pairs as a `StateDelta` of `REPLACE` ops on
/// `state_path`, the wire form Kotlin's `StateStore` decodes.
pub(crate) fn state_delta_bytes(pairs: impl IntoIterator<Item = (String, String)>) -> Vec<u8> {
    let mut delta = ::layout_rust_proto::StateDelta::new();
    let mut ops = delta.operations_mut();
    for (key, value) in pairs {
        let mut op = ::layout_rust_proto::StatePatchOperation::new();
        op.set_op(::layout_rust_proto::PatchOpType::PatchOpReplace);
        op.set_state_path(key);
        let mut lit = ::layout_rust_proto::LiteralValue::new();
        lit.set_string_value(value);
        op.set_value(lit);
        ops.push(op);
    }
    delta.serialize().unwrap_or_default()
}

critical_fn!(
    /// Reports whether the store has any queued changes.
    ///
    /// Two atomic loads on a lock-free queue: no allocation, no JNI call, no
    /// lock, and bounded, so it stays `@CriticalNative`.
    ///
    /// It exists so that the Compose polling loop can find out that nothing
    /// changed without paying for `nativePollStateChanges`, which answers the
    /// same question by allocating a `byte[]`, serializing an empty
    /// `StateDelta` into it, and having Kotlin parse it back. That was the
    /// common outcome -- the loop wakes on a channel signal and re-polls after
    /// every derivation pass -- so the empty case was the one worth making
    /// free.
    fn nativeStateStoreHasPendingStateChanges(handle: jlong) -> jboolean {
        // A stale or closed handle has nothing pending, which is also what the
        // caller should conclude, so the unresolvable case degrades to false.
        let pending = STATE_STORE_HANDLES
            .with(handle, |store| store.has_pending_state_changes())
            .unwrap_or(false);
        if pending {
            1
        } else {
            0
        }
    }
);

/// Drains the change queue into a serialized `StateDelta`.
///
/// Returns null, not a zero-length array, when there is nothing to report. A
/// zero-length `byte[]` is still an allocation the GC has to account for, and
/// Kotlin still has to inspect it to learn it is empty; null is free and the
/// Kotlin declaration is nullable to match. Callers are expected to gate on
/// `nativeHasPendingStateChanges` first, so reaching this with an empty queue
/// means the queue drained between the two calls.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStorePollStateChanges<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jbyteArray {
    let Some(changes) = STATE_STORE_HANDLES.with(handle, |store| store.poll_state_changes()) else {
        return std::ptr::null_mut();
    };
    if changes.is_empty() {
        return std::ptr::null_mut();
    }

    let bytes = state_delta_bytes(changes.into_iter().map(|change| (change.key, change.value)));
    bytes_to_jbytearray(&mut env, &bytes)
}

#[derive(Debug)]
pub(crate) struct JniStorageProvider {
    pub(crate) jvm: jni::JavaVM,
    pub(crate) provider_global: jni::objects::GlobalRef,
    pub(crate) get_method_id: jni::sys::jmethodID,
    pub(crate) set_method_id: jni::sys::jmethodID,
    pub(crate) remove_method_id: jni::sys::jmethodID,
    pub(crate) clear_method_id: jni::sys::jmethodID,
}

unsafe impl Send for JniStorageProvider {}
unsafe impl Sync for JniStorageProvider {}

impl From<jni::errors::Error> for crate::StorageError {
    fn from(e: jni::errors::Error) -> Self {
        crate::StorageError::Failed { details: e.to_string() }
    }
}

impl crate::AetherStorageProvider for JniStorageProvider {
    fn get_item(
        &self,
        namespace: String,
        key: String,
    ) -> Result<Option<Vec<u8>>, crate::StorageError> {
        let mut env = self
            .jvm
            .attach_current_thread_as_daemon()
            .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

        let result: Result<Option<Vec<u8>>, crate::StorageError> =
            env.with_local_frame(16, |env| {
                let jnamespace = env
                    .new_string(&namespace)
                    .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;
                let jkey = env
                    .new_string(&key)
                    .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

                let raw_env = env.get_raw();
                let res_obj = unsafe {
                    let Some(call_object) = (**raw_env).CallObjectMethod else {
                        return Err(crate::StorageError::Failed {
                            details: "CallObjectMethod missing from the JNI function table"
                                .to_string(),
                        });
                    };
                    let val = call_object(
                        raw_env,
                        self.provider_global.as_obj().as_raw(),
                        self.get_method_id,
                        jnamespace.as_raw(),
                        jkey.as_raw(),
                    );
                    if env.exception_check().unwrap_or(false) {
                        let _ = env.exception_clear();
                        return Err(crate::StorageError::Failed {
                            details: "Java exception thrown during StorageProvider.getItem"
                                .to_string(),
                        });
                    }
                    if val.is_null() {
                        return Ok(None);
                    }
                    jni::objects::JByteArray::from_raw(val as jni::sys::jbyteArray)
                };

                let bytes = env
                    .convert_byte_array(&res_obj)
                    .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;
                Ok(Some(bytes))
            });
        if result.is_err() {
            clear_pending_exception(&mut env);
        }
        result
    }

    fn set_item(
        &self,
        namespace: String,
        key: String,
        value: Vec<u8>,
        ttl_secs: i32,
    ) -> Result<(), crate::StorageError> {
        let mut env = self
            .jvm
            .attach_current_thread_as_daemon()
            .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

        let result: Result<(), crate::StorageError> = env.with_local_frame(16, |env| {
            let jnamespace = env
                .new_string(&namespace)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;
            let jkey = env
                .new_string(&key)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;
            let jvalue = env
                .byte_array_from_slice(&value)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

            let raw_env = env.get_raw();
            unsafe {
                let Some(call_void) = (**raw_env).CallVoidMethod else {
                    return Err(crate::StorageError::Failed {
                        details: "CallVoidMethod missing from the JNI function table".to_string(),
                    });
                };
                call_void(
                    raw_env,
                    self.provider_global.as_obj().as_raw(),
                    self.set_method_id,
                    jnamespace.as_raw(),
                    jkey.as_raw(),
                    jvalue.as_raw(),
                    ttl_secs as jni::sys::jint,
                );
            }
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Err(crate::StorageError::Failed {
                    details: "Java exception thrown during StorageProvider.setItem".to_string(),
                });
            }
            Ok(())
        });
        if result.is_err() {
            clear_pending_exception(&mut env);
        }
        result
    }

    fn remove_item(&self, namespace: String, key: String) -> Result<(), crate::StorageError> {
        let mut env = self
            .jvm
            .attach_current_thread_as_daemon()
            .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

        let result: Result<(), crate::StorageError> = env.with_local_frame(16, |env| {
            let jnamespace = env
                .new_string(&namespace)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;
            let jkey = env
                .new_string(&key)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

            let raw_env = env.get_raw();
            unsafe {
                let Some(call_void) = (**raw_env).CallVoidMethod else {
                    return Err(crate::StorageError::Failed {
                        details: "CallVoidMethod missing from the JNI function table".to_string(),
                    });
                };
                call_void(
                    raw_env,
                    self.provider_global.as_obj().as_raw(),
                    self.remove_method_id,
                    jnamespace.as_raw(),
                    jkey.as_raw(),
                );
            }
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Err(crate::StorageError::Failed {
                    details: "Java exception thrown during StorageProvider.removeItem".to_string(),
                });
            }
            Ok(())
        });
        if result.is_err() {
            clear_pending_exception(&mut env);
        }
        result
    }

    fn clear_namespace(&self, namespace: String) -> Result<(), crate::StorageError> {
        let mut env = self
            .jvm
            .attach_current_thread_as_daemon()
            .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

        let result: Result<(), crate::StorageError> = env.with_local_frame(16, |env| {
            let jnamespace = env
                .new_string(&namespace)
                .map_err(|e| crate::StorageError::Failed { details: e.to_string() })?;

            let raw_env = env.get_raw();
            unsafe {
                let Some(call_void) = (**raw_env).CallVoidMethod else {
                    return Err(crate::StorageError::Failed {
                        details: "CallVoidMethod missing from the JNI function table".to_string(),
                    });
                };
                call_void(
                    raw_env,
                    self.provider_global.as_obj().as_raw(),
                    self.clear_method_id,
                    jnamespace.as_raw(),
                );
            }
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Err(crate::StorageError::Failed {
                    details: "Java exception thrown during StorageProvider.clearNamespace"
                        .to_string(),
                });
            }
            Ok(())
        });
        if result.is_err() {
            clear_pending_exception(&mut env);
        }
        result
    }
}

pub(crate) struct JniStateChangeListener {
    pub(crate) jvm: jni::JavaVM,
    pub(crate) listener_global: jni::objects::GlobalRef,
    pub(crate) method_id: jni::sys::jmethodID,
}

unsafe impl Send for JniStateChangeListener {}
unsafe impl Sync for JniStateChangeListener {}

impl StateChangeListener for JniStateChangeListener {
    fn on_state_changed(&self, key: &str, value: &str) {
        // Fires on whatever thread mutated the store, and returns unit, so
        // there is no caller to report to and nothing above us to catch a
        // panic. A dropped notification costs one stale frame; a panic here
        // costs the process.
        let mut env = match self.jvm.attach_current_thread_as_daemon() {
            Ok(env) => env,
            Err(e) => {
                log_error!("Aether JNI: state listener could not attach thread: {}", e);
                return;
            }
        };

        // The local frame is not optional here. This is not a native method
        // invoked from Java, so there is no call frame above us whose return
        // reclaims our local references -- we are on a thread the JVM attached
        // for us, and it stays attached for the life of the process. Without
        // an explicit frame the two strings below are retained until the
        // thread detaches, i.e. two leaked locals for every single state
        // mutation, growing the indirect reference table without bound.
        //
        // 4 is 2 strings plus headroom; `PushLocalFrame` guarantees *at least*
        // the requested capacity.
        let _ = env.with_local_frame::<_, (), jni::errors::Error>(4, |env| {
            let raw_env = env.get_raw();

            let (jkey, jval) = match (env.new_string(key), env.new_string(value)) {
                (Ok(k), Ok(v)) => (k, v),
                (Err(e), _) | (_, Err(e)) => {
                    report_jni_failure(env, "state listener new_string", &e);
                    return Ok(());
                }
            };

            unsafe {
                let Some(call_void) = (**raw_env).CallVoidMethod else {
                    log_error!("Aether JNI: CallVoidMethod missing from the JNI function table");
                    return Ok(());
                };
                call_void(
                    raw_env,
                    self.listener_global.as_obj().as_raw(),
                    self.method_id,
                    jkey.as_raw(),
                    jval.as_raw(),
                );
            }

            // A listener that threw leaves the exception pending on this
            // thread. It is not ours to propagate -- there is no Java frame of
            // ours to return into -- but leaving it pending makes the next JNI
            // call on this thread undefined, and the next call is
            // `PopLocalFrame` on the way out of this closure.
            clear_pending_exception(env);
            Ok(())
        });
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRegisterListener<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    listener: jni::objects::JObject<'local>,
) {
    let Some(store) = STATE_STORE_HANDLES.get(handle) else {
        throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "registerListener on a destroyed StateStore",
        );
        return;
    };

    // A failure here means the listener object is not the shape we compiled
    // against. Registering nothing leaves the UI un-notified, which is a bug
    // the developer will see immediately; aborting the process is not.
    //
    // The closure result is bound before the `match` so its mutable borrow of
    // `env` has ended by the time the error arm needs `env` for reporting.
    let parts = (|| {
        let jvm = env.get_java_vm()?;
        let listener_global = env.new_global_ref(&listener)?;
        let class_obj = env.get_object_class(&listener)?;
        let method_id = env
            .get_method_id(class_obj, "onStateChanged", "(Ljava/lang/String;Ljava/lang/String;)V")?
            .into_raw();
        Ok::<_, jni::errors::Error>((jvm, listener_global, method_id))
    })();
    let (jvm, listener_global, method_id) = match parts {
        Ok(parts) => parts,
        Err(e) => {
            report_jni_failure(&mut env, "nativeStateStoreRegisterListener", &e);
            return;
        }
    };

    let jni_listener = JniStateChangeListener { jvm, listener_global, method_id };
    store.register_listener(Box::new(jni_listener));
}

/// Not a critical native: dropping the registered listeners releases their
/// `GlobalRef`s, and `DeleteGlobalRef` is a JNI call. A critical native has no
/// `JNIEnv` and never leaves native state, so it may not make one.
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreUnregisterListeners<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    STATE_STORE_HANDLES.with(handle, |store| store.unregister_listeners());
}

pub(crate) struct JniLocaleFormatter {
    pub(crate) jvm: jni::JavaVM,
    pub(crate) formatter_global: jni::objects::GlobalRef,
    pub(crate) current_locale_method_id: jni::sys::jmethodID,
    pub(crate) format_number_method_id: jni::sys::jmethodID,
    pub(crate) format_date_time_method_id: jni::sys::jmethodID,
    /// `formatRelativeTimeJni(DLjava/lang/String;...)`; null when the Kotlin
    /// formatter predates it (core then uses the `en-US` fallback).
    pub(crate) format_relative_time_method_id: jni::sys::jmethodID,
    /// `formatListJni(Ljava/lang/String;...)`; null when absent (see above).
    pub(crate) format_list_method_id: jni::sys::jmethodID,
}

/// Separator used to pass list items to `formatListJni` as one string
/// (U+001F INFORMATION SEPARATOR ONE never appears in display strings).
pub(crate) const JNI_LIST_ITEM_SEPARATOR: &str = "\u{1f}";

impl JniLocaleFormatter {
    /// Calls a `(D?, String...) -> String` formatter method. Returns `""` on any
    /// failure (missing method, exception, null) so core falls back to `en-US`.
    pub(crate) fn call_string_method(
        &self,
        method_id: jni::sys::jmethodID,
        leading_double: Option<f64>,
        args: &[&str],
    ) -> String {
        if method_id.is_null() {
            return String::new();
        }
        let mut env = match self.jvm.attach_current_thread_as_daemon() {
            Ok(env) => env,
            Err(e) => {
                log_error!("Aether JNI: locale formatter could not attach thread: {}", e);
                return String::new();
            }
        };
        let res: Result<String, jni::errors::Error> = env.with_local_frame(16, |env| {
            let mut j_args = Vec::with_capacity(args.len());
            for a in args {
                j_args.push(env.new_string(a)?);
            }
            let raw_env = env.get_raw();
            let obj = self.formatter_global.as_obj().as_raw();
            let jstr_obj = unsafe {
                let Some(call_object) = (**raw_env).CallObjectMethod else {
                    return Ok(String::new());
                };
                let raw = |i: usize| j_args.get(i).map_or(std::ptr::null_mut(), |s| s.as_raw());
                let val = match (leading_double, args.len()) {
                    (Some(d), 4) => call_object(
                        raw_env,
                        obj,
                        method_id,
                        d as jdouble,
                        raw(0),
                        raw(1),
                        raw(2),
                        raw(3),
                    ),
                    (None, 4) => {
                        call_object(raw_env, obj, method_id, raw(0), raw(1), raw(2), raw(3))
                    }
                    _ => return Ok(String::new()),
                };
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                    return Ok(String::new());
                }
                if val.is_null() {
                    return Ok(String::new());
                }
                JString::from_raw(val as jstring)
            };
            let s = match env.get_string(&jstr_obj) {
                Ok(js) => js.into(),
                Err(_) => String::new(),
            };
            clear_pending_exception(env);
            Ok(s)
        });
        if res.is_err() {
            clear_pending_exception(&mut env);
        }
        res.unwrap_or_default()
    }
}

impl std::fmt::Debug for JniLocaleFormatter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JniLocaleFormatter").finish()
    }
}

unsafe impl Send for JniLocaleFormatter {}
unsafe impl Sync for JniLocaleFormatter {}

impl crate::AetherLocaleFormatter for JniLocaleFormatter {
    fn current_locale(&self) -> String {
        let mut env = match self.jvm.attach_current_thread_as_daemon() {
            Ok(env) => env,
            Err(e) => {
                log_error!("Aether JNI: locale formatter could not attach thread: {}", e);
                return "en-US".to_string();
            }
        };

        let res: Result<String, jni::errors::Error> = env.with_local_frame(4, |env| {
            let raw_env = env.get_raw();
            let jstr_obj = unsafe {
                let Some(call_object) = (**raw_env).CallObjectMethod else {
                    return Ok("en-US".to_string());
                };
                let val = call_object(
                    raw_env,
                    self.formatter_global.as_obj().as_raw(),
                    self.current_locale_method_id,
                );
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                    return Ok("en-US".to_string());
                }
                if val.is_null() {
                    return Ok("en-US".to_string());
                }
                JString::from_raw(val as jstring)
            };
            let s = match env.get_string(&jstr_obj) {
                Ok(js) => js.into(),
                Err(_) => "en-US".to_string(),
            };
            clear_pending_exception(env);
            Ok(s)
        });
        if res.is_err() {
            clear_pending_exception(&mut env);
        }
        res.unwrap_or_else(|_| "en-US".to_string())
    }

    fn format_number(&self, value: f64, options: crate::NumberFormatOptions) -> String {
        let fallback_opts: aether_common::number_format::NumberFormatOptions =
            options.clone().into();
        let mut env = match self.jvm.attach_current_thread_as_daemon() {
            Ok(env) => env,
            Err(e) => {
                log_error!("Aether JNI: locale formatter could not attach thread: {}", e);
                return aether_common::number_format::format_number_fallback(value, &fallback_opts);
            }
        };

        let res: Result<String, jni::errors::Error> = env.with_local_frame(24, |env| {
            let j_style = env.new_string(options.style.as_deref().unwrap_or(""))?;
            let j_currency = env.new_string(options.currency.as_deref().unwrap_or(""))?;
            let j_currency_display =
                env.new_string(options.currency_display.as_deref().unwrap_or(""))?;
            let j_unit = env.new_string(options.unit.as_deref().unwrap_or(""))?;
            let j_unit_display = env.new_string(options.unit_display.as_deref().unwrap_or(""))?;
            let j_notation = env.new_string(options.notation.as_deref().unwrap_or(""))?;
            let j_compact_display =
                env.new_string(options.compact_display.as_deref().unwrap_or(""))?;
            let j_sign_display = env.new_string(options.sign_display.as_deref().unwrap_or(""))?;
            let j_locale = env.new_string(options.locale.as_deref().unwrap_or(""))?;

            let use_grouping: jint = match options.use_grouping {
                Some(true) => 1,
                Some(false) => 0,
                None => -1,
            };
            let min_int: jint = options.minimum_integer_digits.unwrap_or(-1);
            let min_frac: jint = options.minimum_fraction_digits.unwrap_or(-1);
            let max_frac: jint = options.maximum_fraction_digits.unwrap_or(-1);
            let min_sig: jint = options.minimum_significant_digits.unwrap_or(-1);
            let max_sig: jint = options.maximum_significant_digits.unwrap_or(-1);

            let raw_env = env.get_raw();
            let jstr_obj = unsafe {
                let Some(call_object) = (**raw_env).CallObjectMethod else {
                    return Ok(aether_common::number_format::format_number_fallback(
                        value,
                        &fallback_opts,
                    ));
                };
                let val = call_object(
                    raw_env,
                    self.formatter_global.as_obj().as_raw(),
                    self.format_number_method_id,
                    value as jdouble,
                    j_style.as_raw(),
                    j_currency.as_raw(),
                    j_currency_display.as_raw(),
                    j_unit.as_raw(),
                    j_unit_display.as_raw(),
                    j_notation.as_raw(),
                    j_compact_display.as_raw(),
                    j_sign_display.as_raw(),
                    use_grouping,
                    min_int,
                    min_frac,
                    max_frac,
                    min_sig,
                    max_sig,
                    j_locale.as_raw(),
                );
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                    return Ok(aether_common::number_format::format_number_fallback(
                        value,
                        &fallback_opts,
                    ));
                }
                if val.is_null() {
                    return Ok(aether_common::number_format::format_number_fallback(
                        value,
                        &fallback_opts,
                    ));
                }
                JString::from_raw(val as jstring)
            };
            let s = match env.get_string(&jstr_obj) {
                Ok(js) => js.into(),
                Err(_) => {
                    aether_common::number_format::format_number_fallback(value, &fallback_opts)
                }
            };
            clear_pending_exception(env);
            Ok(s)
        });
        if res.is_err() {
            clear_pending_exception(&mut env);
        }
        res.unwrap_or_else(|_| {
            aether_common::number_format::format_number_fallback(value, &fallback_opts)
        })
    }

    fn format_date_time(&self, epoch_ms: f64, options: crate::DateTimeFormatOptions) -> String {
        let mut env = match self.jvm.attach_current_thread_as_daemon() {
            Ok(env) => env,
            Err(e) => {
                log_error!("Aether JNI: locale formatter could not attach thread: {}", e);
                return String::new();
            }
        };

        let res: Result<String, jni::errors::Error> = env.with_local_frame(24, |env| {
            let j_preset = env.new_string(options.preset.as_deref().unwrap_or(""))?;
            let j_date_style = env.new_string(options.date_style.as_deref().unwrap_or(""))?;
            let j_time_style = env.new_string(options.time_style.as_deref().unwrap_or(""))?;
            let j_time_zone = env.new_string(options.time_zone.as_deref().unwrap_or(""))?;
            let j_year = env.new_string(options.year.as_deref().unwrap_or(""))?;
            let j_month = env.new_string(options.month.as_deref().unwrap_or(""))?;
            let j_day = env.new_string(options.day.as_deref().unwrap_or(""))?;
            let j_weekday = env.new_string(options.weekday.as_deref().unwrap_or(""))?;
            let j_hour = env.new_string(options.hour.as_deref().unwrap_or(""))?;
            let j_minute = env.new_string(options.minute.as_deref().unwrap_or(""))?;
            let j_second = env.new_string(options.second.as_deref().unwrap_or(""))?;
            let j_locale = env.new_string(options.locale.as_deref().unwrap_or(""))?;

            let hour12: jint = match options.hour12 {
                Some(true) => 1,
                Some(false) => 0,
                None => -1,
            };

            let raw_env = env.get_raw();
            let jstr_obj = unsafe {
                let Some(call_object) = (**raw_env).CallObjectMethod else {
                    return Ok(String::new());
                };
                let val = call_object(
                    raw_env,
                    self.formatter_global.as_obj().as_raw(),
                    self.format_date_time_method_id,
                    epoch_ms as jdouble,
                    j_preset.as_raw(),
                    j_date_style.as_raw(),
                    j_time_style.as_raw(),
                    j_time_zone.as_raw(),
                    j_year.as_raw(),
                    j_month.as_raw(),
                    j_day.as_raw(),
                    j_weekday.as_raw(),
                    j_hour.as_raw(),
                    j_minute.as_raw(),
                    j_second.as_raw(),
                    hour12,
                    j_locale.as_raw(),
                );
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                    return Ok(String::new());
                }
                if val.is_null() {
                    return Ok(String::new());
                }
                JString::from_raw(val as jstring)
            };
            let s = match env.get_string(&jstr_obj) {
                Ok(js) => js.into(),
                Err(_) => String::new(),
            };
            clear_pending_exception(env);
            Ok(s)
        });
        if res.is_err() {
            clear_pending_exception(&mut env);
        }
        res.unwrap_or_default()
    }

    fn format_relative_time(
        &self,
        value: f64,
        unit: String,
        options: crate::RelativeTimeFormatOptions,
    ) -> String {
        self.call_string_method(
            self.format_relative_time_method_id,
            Some(value),
            &[
                &unit,
                options.numeric.as_deref().unwrap_or(""),
                options.style.as_deref().unwrap_or(""),
                options.locale.as_deref().unwrap_or(""),
            ],
        )
    }

    fn format_list(&self, items: Vec<String>, options: crate::ListFormatOptions) -> String {
        let joined = items.join(JNI_LIST_ITEM_SEPARATOR);
        self.call_string_method(
            self.format_list_method_id,
            None,
            &[
                &joined,
                options.list_type.as_deref().unwrap_or(""),
                options.style.as_deref().unwrap_or(""),
                options.locale.as_deref().unwrap_or(""),
            ],
        )
    }
}

/// Looks up an optional formatter method, clearing the `NoSuchMethodError` and
/// returning null when an older Kotlin formatter does not declare it.
pub(crate) fn optional_method_id(
    env: &mut JNIEnv<'_>,
    class_obj: &jni::objects::JClass<'_>,
    name: &str,
    sig: &str,
) -> jni::sys::jmethodID {
    match env.get_method_id(class_obj, name, sig) {
        Ok(id) => id.into_raw(),
        Err(_) => {
            clear_pending_exception(env);
            std::ptr::null_mut()
        }
    }
}

pub(crate) static CACHED_DEFAULT_LOCALE_FORMATTER: std::sync::OnceLock<(
    jni::objects::GlobalRef,
    std::sync::Arc<dyn crate::AetherLocaleFormatter>,
)> = std::sync::OnceLock::new();

pub(crate) static STATE_STORE_CLASS: std::sync::OnceLock<(jni::JavaVM, jni::objects::GlobalRef)> =
    std::sync::OnceLock::new();

pub(crate) fn build_jni_locale_formatter<'local>(
    env: &mut JNIEnv<'local>,
    formatter: &jni::objects::JObject<'local>,
) -> Result<
    (jni::objects::GlobalRef, std::sync::Arc<dyn crate::AetherLocaleFormatter>),
    jni::errors::Error,
> {
    let jvm = env.get_java_vm()?;
    let formatter_global = env.new_global_ref(formatter)?;
    let formatter_global_cache = env.new_global_ref(formatter)?;
    let class_obj = env.get_object_class(formatter)?;
    let current_locale_method_id =
        env.get_method_id(&class_obj, "currentLocale", "()Ljava/lang/String;")?.into_raw();
    let format_number_method_id = env
        .get_method_id(
            &class_obj,
            "formatNumberJni",
            "(DLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IIIIIILjava/lang/String;)Ljava/lang/String;",
        )?
        .into_raw();
    let format_date_time_method_id = env
        .get_method_id(
            &class_obj,
            "formatDateTimeJni",
            "(DLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)Ljava/lang/String;",
        )?
        .into_raw();
    let format_relative_time_method_id = optional_method_id(
        env,
        &class_obj,
        "formatRelativeTimeJni",
        "(DLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    );
    let format_list_method_id = optional_method_id(
        env,
        &class_obj,
        "formatListJni",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    );
    let jni_formatter: std::sync::Arc<dyn crate::AetherLocaleFormatter> =
        std::sync::Arc::new(JniLocaleFormatter {
            jvm,
            formatter_global,
            current_locale_method_id,
            format_number_method_id,
            format_date_time_method_id,
            format_relative_time_method_id,
            format_list_method_id,
        });
    Ok((formatter_global_cache, jni_formatter))
}

/// Lazily obtains and caches `StateStore.obtainDefaultLocaleFormatter()` on the first
/// locale-formatted expression evaluation so cold start does not load `IcuLocaleFormatter`.
pub(crate) fn default_jni_locale_formatter(
) -> Option<std::sync::Arc<dyn crate::AetherLocaleFormatter>> {
    if let Some((_, cached_arc)) = CACHED_DEFAULT_LOCALE_FORMATTER.get() {
        return Some(std::sync::Arc::clone(cached_arc));
    }
    let (jvm, class_ref) = STATE_STORE_CLASS.get()?;
    let mut env = jvm.attach_current_thread_as_daemon().ok()?;
    let class_obj: &JClass = class_ref.as_obj().into();
    let method_id = match env.get_static_method_id(
        class_obj,
        "obtainDefaultLocaleFormatter",
        "()Lcom/google/aetherux/render/AetherLocaleFormatter;",
    ) {
        Ok(id) => id,
        Err(e) => {
            report_jni_failure(&mut env, "get_static_method_id(obtainDefaultLocaleFormatter)", &e);
            return None;
        }
    };
    // SAFETY: signature matches `()Lcom/google/aetherux/render/AetherLocaleFormatter;` with no
    // args.
    let result = unsafe {
        env.call_static_method_unchecked(
            class_obj,
            method_id,
            jni::signature::ReturnType::Object,
            &[],
        )
    };
    let obj = match result {
        Ok(val) => match val.l() {
            Ok(o) => o,
            Err(_) => {
                clear_pending_exception(&mut env);
                return None;
            }
        },
        Err(e) => {
            report_jni_failure(&mut env, "StateStore.obtainDefaultLocaleFormatter", &e);
            return None;
        }
    };
    if obj.is_null() {
        return None;
    }
    let built = build_jni_locale_formatter(&mut env, &obj);
    let _ = env.delete_local_ref(obj);
    let (formatter_global_cache, jni_formatter) = match built {
        Ok(pair) => pair,
        Err(e) => {
            report_jni_failure(&mut env, "default_jni_locale_formatter", &e);
            return None;
        }
    };
    let _ = CACHED_DEFAULT_LOCALE_FORMATTER
        .set((formatter_global_cache, std::sync::Arc::clone(&jni_formatter)));
    Some(jni_formatter)
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreSetLocaleFormatter<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    formatter: jni::objects::JObject<'local>,
) {
    let Some(store) = STATE_STORE_HANDLES.get(handle) else {
        throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "setLocaleFormatter on a destroyed StateStore",
        );
        return;
    };

    if formatter.is_null() {
        store.clear_locale_formatter();
        return;
    }

    if crate::upb_parser::template_archetypes_enabled() {
        if let Some((cached_ref, cached_arc)) = CACHED_DEFAULT_LOCALE_FORMATTER.get() {
            if env.is_same_object(&formatter, cached_ref).unwrap_or(false) {
                store.set_locale_formatter_arc(std::sync::Arc::clone(cached_arc));
                return;
            }
        }
    }

    let (formatter_global_cache, jni_formatter) =
        match build_jni_locale_formatter(&mut env, &formatter) {
            Ok(pair) => pair,
            Err(e) => {
                report_jni_failure(&mut env, "nativeStateStoreSetLocaleFormatter", &e);
                return;
            }
        };
    let _ = CACHED_DEFAULT_LOCALE_FORMATTER
        .set((formatter_global_cache, std::sync::Arc::clone(&jni_formatter)));
    store.set_locale_formatter_arc(jni_formatter);
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreBumpLocaleGeneration<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jlong {
    STATE_STORE_HANDLES.with(handle, |store| store.bump_locale_generation() as jlong).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreApplyEntityPatches<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    params_bytes: JByteArray<'local>,
    is_trusted: jboolean,
) -> jint {
    let bytes = jbytearray_to_vec(&mut env, &params_bytes);
    STATE_STORE_HANDLES
        .with(handle, |store| store.apply_entity_patches(bytes, is_trusted != 0) as jint)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRollbackEntityMutation<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    rollback_id: JString<'local>,
) -> jboolean {
    let rid = jstring_to_rust_string(&mut env, rollback_id);
    if STATE_STORE_HANDLES
        .with(handle, |store| store.rollback_entity_mutation(rid))
        .unwrap_or(false)
    {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreCommitEntityMutation<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    rollback_id: JString<'local>,
) -> jboolean {
    let rid = jstring_to_rust_string(&mut env, rollback_id);
    if STATE_STORE_HANDLES.with(handle, |store| store.commit_entity_mutation(rid)).unwrap_or(false)
    {
        1
    } else {
        0
    }
}

/// `StateStore::rename_entity_mutation`: moves frame `from` to `to` (offline queue, §6a).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreRenameEntityMutation<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    from: JString<'local>,
    to: JString<'local>,
) -> jboolean {
    let from = jstring_to_rust_string(&mut env, from);
    let to = jstring_to_rust_string(&mut env, to);
    if STATE_STORE_HANDLES
        .with(handle, |store| store.rename_entity_mutation(from, to))
        .unwrap_or(false)
    {
        1
    } else {
        0
    }
}

/// Checks outbound `url` against an MCP App guest store's `connectDomains`
/// (`StateStore::mcp_app_is_connect_allowed`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreMcpAppIsConnectAllowed<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    url: JString<'local>,
) -> jboolean {
    let url = jstring_to_rust_string(&mut env, url);
    jboolean::from(
        STATE_STORE_HANDLES
            .with(handle, |store| store.mcp_app_is_connect_allowed(url))
            .unwrap_or(false),
    )
}

/// Drains queued `Aether.mcpApp.*` JSON-RPC requests/notifications from a guest store
/// (`StateStore::mcp_app_drain_guest_requests`).
#[no_mangle]
pub unsafe extern "system" fn nativeStateStoreMcpAppDrainGuestRequests<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jbyteArray {
    let bytes = STATE_STORE_HANDLES
        .with(handle, |store| store.mcp_app_drain_guest_requests())
        .unwrap_or_default();
    if bytes.is_empty() {
        std::ptr::null_mut()
    } else {
        bytes_to_jbytearray(&mut env, &bytes)
    }
}
