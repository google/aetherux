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

//! `AotEngine`, `Router`, `AetherHostState`, and `LayoutCache` JNI implementations.

use super::*;

// =============================================================================
// AotEngine JNI Implementations
// =============================================================================

/// Constructs an engine bound to `state_store_handle`.
///
/// Registers the whole plugin set, so it allocates without a useful bound and
/// cannot be a critical native.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineCreate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    state_store_handle: jlong,
) -> jlong {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        // A stale or fabricated store handle. Returning 0 makes the Kotlin
        // constructor throw, which is the correct place for this to surface.
        log_error!("Aether JNI: nativeEngineCreate got an unresolvable StateStore handle");
        return INVALID_HANDLE;
    };
    ENGINE_HANDLES.insert(std::sync::Arc::new(AotEngine::new(state_store, None)))
}

/// Releases the engine handle and the router handle derived from it.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    let _ = ENGINE_HANDLES.remove(handle);
}

/// Publishes environment keys, each of which notifies state listeners.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineUpdateEnvironment<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    color_scheme: JString<'local>,
    font_scale: jdouble,
    viewport_width: jdouble,
    viewport_height: jdouble,
    platform: JString<'local>,
) {
    let cs_str = jstring_to_rust_string(&mut env, color_scheme);
    let plat_str = jstring_to_rust_string(&mut env, platform);
    ENGINE_HANDLES.with(handle, |engine| {
        engine.update_environment(cs_str, font_scale, viewport_width, viewport_height, plat_str)
    });
}

/// Runs arbitrary script through the Boa interpreter with the route's trust
/// level and RPC allowlist, so an untrusted route's script is confined to the
/// sandbox exactly as its typed commands are. `row_scope` is the dispatching
/// action's serialized `Action.row_scope` (empty binds nothing); see
/// `AotEngine::evaluate_script_sandboxed_in_row_scope`.
///
/// Unbounded by construction -- the script is attacker-influenced input -- so
/// this is a plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineEvaluateScript<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    script: JString<'local>,
    namespace_id: JString<'local>,
    is_trusted: jboolean,
    allowed_rpc: JObjectArray<'local>,
    row_scope: jni::objects::JByteArray<'local>,
) -> jbyteArray {
    let script_str = jstring_to_rust_string(&mut env, script);
    let ns_str = jstring_to_rust_string(&mut env, namespace_id);
    let allowed = jarray_to_strings(&mut env, &allowed_rpc);
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let res = ENGINE_HANDLES
        .with(handle, |engine| {
            engine.evaluate_script_sandboxed_in_row_scope(
                script_str,
                ns_str,
                is_trusted != 0,
                allowed,
                scope,
            )
        })
        .unwrap_or_default();
    bytes_to_jbytearray(&mut env, &res)
}

/// `locals` is a flattened `[name0, value0, name1, value1, ...]` array of
/// string-valued variables the expression can read; see `AotEngine::evaluate_ast`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineEvaluateAst<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    ast_bytes: jni::objects::JByteArray<'local>,
    locals: JObjectArray<'local>,
) -> jstring {
    // Was a bare `convert_byte_array(...).unwrap_or_default()`, which leaves a
    // pending exception on failure; `jbytearray_to_vec` reports and clears.
    let bytes = jbytearray_to_vec(&mut env, &ast_bytes);
    let locals = jarray_to_pairs(&mut env, &locals);
    let res = ENGINE_HANDLES
        .with(handle, |engine| engine.evaluate_ast_with_locals(&bytes, &locals))
        .unwrap_or_default();
    rust_str_to_jstring(&mut env, &res)
}

/// Evaluates an AST with the variables of `row_scope`, a serialized
/// `Action.row_scope` (`LiteralStruct`; empty binds nothing). See
/// `AotEngine::evaluate_ast_in_row_scope`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineEvaluateAstInRowScope<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    ast_bytes: jni::objects::JByteArray<'local>,
    row_scope: jni::objects::JByteArray<'local>,
) -> jstring {
    let bytes = jbytearray_to_vec(&mut env, &ast_bytes);
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let res = ENGINE_HANDLES
        .with(handle, |engine| engine.evaluate_ast_in_row_scope(&bytes, &scope))
        .unwrap_or_default();
    rust_str_to_jstring(&mut env, &res)
}

/// `row_scope` with `name` bound to `ast_bytes` evaluated in it (a `LET` binding). See
/// `AotEngine::row_scope_with_binding`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineRowScopeWith<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    row_scope: jni::objects::JByteArray<'local>,
    name: jni::objects::JString<'local>,
    ast_bytes: jni::objects::JByteArray<'local>,
) -> jbyteArray {
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let name = jstring_to_rust_string(&mut env, name);
    let bytes = jbytearray_to_vec(&mut env, &ast_bytes);
    let res = ENGINE_HANDLES
        .with(handle, |engine| engine.row_scope_with_binding(&scope, &name, &bytes))
        .unwrap_or(scope);
    bytes_to_jbytearray(&mut env, &res)
}

/// One row scope per element of `list_ast` (a `FOR_EACH`), as a cursor: `i32 n`, then `n`
/// byte strings. See `AotEngine::row_scopes_for_each`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineForEachRowScopes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    row_scope: jni::objects::JByteArray<'local>,
    list_ast: jni::objects::JByteArray<'local>,
    item_binding: jni::objects::JString<'local>,
    index_binding: jni::objects::JString<'local>,
) -> jbyteArray {
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let list = jbytearray_to_vec(&mut env, &list_ast);
    let item = jstring_to_rust_string(&mut env, item_binding);
    let index = jstring_to_rust_string(&mut env, index_binding);
    let scopes = ENGINE_HANDLES
        .with(handle, |engine| engine.row_scopes_for_each(&scope, &list, &item, &index))
        .unwrap_or_default();
    let mut buf = Vec::new();
    crate::cursor_codec::write_i32(&mut buf, i32::try_from(scopes.len()).unwrap_or(0));
    for s in &scopes {
        crate::cursor_codec::write_bytes(&mut buf, s);
    }
    bytes_to_jbytearray(&mut env, &buf)
}

/// Resolves an `Action.commands_ref` AST against the screen's command table;
/// returns the commands in the `cursor_codec::write_command_list` layout.
/// `row_scope` is the action's serialized `Action.row_scope`, as for
/// `nativeEngineEvaluateAstInRowScope`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineResolveCommandsRef<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    ast_bytes: jni::objects::JByteArray<'local>,
    row_scope: jni::objects::JByteArray<'local>,
) -> jbyteArray {
    let bytes = jbytearray_to_vec(&mut env, &ast_bytes);
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let res = ENGINE_HANDLES
        .with(handle, |engine| {
            engine.resolve_commands_ref_in_scope(&bytes, crate::row_scope_locals(&scope))
        })
        .unwrap_or_default();
    bytes_to_jbytearray(&mut env, &res)
}

/// Evaluates a state-write AST (`SET_STATE.value_expr`, `optimistic_state`)
/// to a typed result; returns `EvaluatedStateWrites::to_cursor_bytes`.
/// `row_scope` is as for `nativeEngineEvaluateAstInRowScope`.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineEvaluateStateWrites<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    ast_bytes: jni::objects::JByteArray<'local>,
    row_scope: jni::objects::JByteArray<'local>,
) -> jbyteArray {
    let bytes = jbytearray_to_vec(&mut env, &ast_bytes);
    let scope = jbytearray_to_vec(&mut env, &row_scope);
    let res = ENGINE_HANDLES
        .with(handle, |engine| {
            engine
                .evaluate_state_writes_in_scope(&bytes, crate::row_scope_locals(&scope))
                .to_cursor_bytes()
        })
        .unwrap_or_else(|| crate::EvaluatedStateWrites::default().to_cursor_bytes());
    bytes_to_jbytearray(&mut env, &res)
}

#[no_mangle]
pub unsafe extern "system" fn nativeEngineResolvePluginResult<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    result_bytes: JByteArray<'local>,
) {
    let bytes = jbytearray_to_vec(&mut env, &result_bytes);
    ENGINE_HANDLES.with(handle, |engine| {
        engine.resolve_plugin_result(bytes);
    });
}

/// Resolves a `PluginResult` proto into the Boa runtime and returns serialized
/// `ScriptExecutionResponse` bytes carrying any chained plugin calls queued by
/// the resumed continuation.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineResolvePluginResultAndFlush<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    result_bytes: JByteArray<'local>,
) -> jbyteArray {
    let bytes = jbytearray_to_vec(&mut env, &result_bytes);
    let res = ENGINE_HANDLES
        .with(handle, |engine| engine.resolve_plugin_result_and_flush(bytes))
        .unwrap_or_default();
    bytes_to_jbytearray(&mut env, &res)
}

/// Returns a handle to the engine's router.
///
/// This used to be `Arc::into_raw(engine.get_router())` with no matching
/// `from_raw` anywhere -- there was no `nativeRouterDestroy` and the Kotlin
/// `Router.destroy()` was a no-op -- so every call permanently leaked a strong
/// count, pinning the router and with it every registered route template.
///
/// Now the router lives in a handle table like everything else, and
/// `nativeRouterDestroy` releases it. The Kotlin side caches the `Router`
/// wrapper per engine so this is called once, not once per navigation.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineGetRouter<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jlong {
    let Some(router) = ENGINE_HANDLES.with(handle, |engine| engine.get_router()) else {
        return INVALID_HANDLE;
    };
    ROUTER_HANDLES.insert(router)
}

/// Runs the viewport's script module through the Boa interpreter.
///
/// Was `@CriticalNative`. It reaches Java twice over: the script can call
/// `Aether.setState`, and the engine unconditionally writes `_error.sandbox`
/// afterwards -- both of which notify state listeners, and a listener on
/// Android is a `CallVoidMethod` into Kotlin. A critical native has no
/// `JNIEnv` and its thread never transitions, so calling into the JVM from one
/// is undefined behavior. It also runs a JS interpreter, which is not bounded
/// work by any definition. Plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineRunStateDerivation<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    viewport_handle: jlong,
) {
    let Some(viewport_state) = VIEWPORT_HANDLES.get(viewport_handle) else {
        return;
    };
    ENGINE_HANDLES.with(handle, |engine| engine.run_state_derivation(viewport_state));
}

/// Runs the viewport's state-derivation module inside `namespace_id` (when untrusted) and
/// returns serialized `ScriptExecutionResponse` bytes carrying any queued plugin calls.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineRunStateDerivationAndFlush<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    viewport_handle: jlong,
    namespace_id: JString<'local>,
) -> jbyteArray {
    let Some(viewport_state) = VIEWPORT_HANDLES.get(viewport_handle) else {
        return bytes_to_jbytearray(&mut env, &[]);
    };
    let ns_str = jstring_to_rust_string(&mut env, namespace_id);
    let res = ENGINE_HANDLES
        .with(handle, |engine| {
            engine.run_state_derivation_and_flush_in_namespace(viewport_state, ns_str)
        })
        .unwrap_or_default();
    bytes_to_jbytearray(&mut env, &res)
}

/// Queues a viewport refresh.
///
/// Takes the router's command-queue mutex, so it is not critical-native
/// material even though it does not reach Java: a critical native must not
/// block, and a lock can. `@FastNative` on the Kotlin side.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineRefreshViewport<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    ENGINE_HANDLES.with(handle, |engine| engine.refresh_viewport());
}

/// Evaluates a whole JS bundle. Unbounded; plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineLoadJsBundle<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    bundle_js: JString<'local>,
) {
    let js_str = jstring_to_rust_string(&mut env, bundle_js);
    ENGINE_HANDLES.with(handle, |engine| {
        if let Err(e) = engine.load_js_bundle(js_str) {
            log_error!("Aether JNI: nativeEngineLoadJsBundle failed: {:?}", e);
        }
    });
}

/// Evaluates a screen's companion `script_module` at top level (`wrap = false`,
/// `AotEngine::evaluate_script_module`) with explicit route trust and namespace isolation.
#[no_mangle]
pub unsafe extern "system" fn nativeEngineEvaluateScriptModule<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    script: JString<'local>,
    namespace_id: JString<'local>,
    is_trusted: jboolean,
) -> jbyteArray {
    let script_str = jstring_to_rust_string(&mut env, script);
    let ns_str = jstring_to_rust_string(&mut env, namespace_id);
    let res = ENGINE_HANDLES
        .with(handle, |engine| engine.evaluate_script_module(script_str, ns_str, is_trusted != 0))
        .unwrap_or_default();
    bytes_to_jbytearray(&mut env, &res)
}

/// Resolves a pending `Aether.mcpApp.*` Promise (`callback_id`) with `reply_json`
/// (`AotEngine::mcp_app_resolve_guest_reply`).
#[no_mangle]
pub unsafe extern "system" fn nativeEngineMcpAppResolveGuestReply<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    callback_id: JString<'local>,
    reply_json: JString<'local>,
) -> jbyteArray {
    let callback_id = jstring_to_rust_string(&mut env, callback_id);
    let reply_json = jstring_to_rust_string(&mut env, reply_json);
    let bytes = ENGINE_HANDLES
        .with(handle, |engine| engine.mcp_app_resolve_guest_reply(callback_id, reply_json))
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// Runs `Aether.mcpApp.onTeardown` callbacks, marks `mcp.active = false`, and retires the guest
/// Boa realm (`AotEngine::mcp_app_invoke_guest_teardown`).
#[no_mangle]
pub unsafe extern "system" fn nativeEngineMcpAppInvokeGuestTeardown<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    ENGINE_HANDLES.with(handle, |engine| engine.mcp_app_invoke_guest_teardown());
}

// =============================================================================
// Router JNI Implementations
// =============================================================================

/// Releases this process's reference to the `Router`.
///
/// `nativeEngineGetRouter` installs a fresh `Arc` clone into `ROUTER_HANDLES`
/// on every call; without this the strong count only ever went up, which kept
/// the router -- and therefore every registered route's layout bytes -- alive
/// for the life of the process. `remove` is idempotent, so a double `close()`
/// from Kotlin is harmless.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    ROUTER_HANDLES.remove(handle);
}

#[no_mangle]
pub unsafe extern "system" fn nativeRouterPollNavigationCommands<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jbyteArray {
    let Some(commands) = ROUTER_HANDLES.with(handle, |r| r.poll_navigation_commands()) else {
        return bytes_to_jbytearray(&mut env, &[]);
    };

    let mut payload = ::layout_rust_proto::NavigationPayload::new();
    let mut commands_list = payload.commands_mut();

    for cmd in commands {
        let mut proto_cmd = ::layout_rust_proto::NavigationCommand::new();
        match cmd {
            ShellNavigationCommand::PushScreen { path, layout_bytes, transition } => {
                proto_cmd.set_type("PushScreen");
                proto_cmd.set_path(&path);
                // `layout_bytes` is a proto `bytes` field. It used to be
                // base64'd into `params["layout_base64"]`, which cost 33%
                // inflation plus a `String` round-trip on both sides for data
                // the wire format can already carry verbatim.
                proto_cmd.set_layout_bytes(&layout_bytes);
                proto_cmd.set_transition(::layout_rust_proto::ScreenTransition::from(transition));
            }
            ShellNavigationCommand::PopScreen { path } => {
                proto_cmd.set_type("PopScreen");
                proto_cmd.set_path(&path);
            }
            ShellNavigationCommand::ReplaceScreen { path, layout_bytes, transition } => {
                proto_cmd.set_type("ReplaceScreen");
                proto_cmd.set_path(&path);
                proto_cmd.set_layout_bytes(&layout_bytes);
                proto_cmd.set_transition(::layout_rust_proto::ScreenTransition::from(transition));
            }
            ShellNavigationCommand::ReloadScreen { path } => {
                proto_cmd.set_type("ReloadScreen");
                proto_cmd.set_path(&path);
            }
            ShellNavigationCommand::RefreshViewport => {
                proto_cmd.set_type("RefreshViewport");
            }
        }
        commands_list.push(proto_cmd);
    }

    let bytes = payload.serialize().unwrap_or_default();
    bytes_to_jbytearray(&mut env, &bytes)
}

#[no_mangle]
pub unsafe extern "system" fn nativeRouterRegisterRoute<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
    layout_bytes: JByteArray<'local>,
) {
    let path_str = jstring_to_rust_string(&mut env, path);
    let bytes = jbytearray_to_vec(&mut env, &layout_bytes);
    ROUTER_HANDLES.with(handle, |r| r.register_route(path_str, bytes));
}

#[no_mangle]
pub unsafe extern "system" fn nativeRouterPush<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
    flat_params: JObjectArray<'local>,
    // A `ScreenTransition` enum number. Passed as a primitive so the hop stays
    // allocation-free; `0` means UNSPECIFIED.
    transition: jint,
) {
    let path_str = jstring_to_rust_string(&mut env, path);

    let params: Vec<RouteParam> = jarray_to_pairs(&mut env, &flat_params)
        .into_iter()
        .map(|(key, value)| RouteParam { key, value })
        .collect();
    ROUTER_HANDLES.with(handle, |r| {
        let _ = r.push(path_str, params, transition);
    });
}

/// The `replace: true` counterpart to `nativeRouterPush`. Identical argument
/// shape, so the two registration signatures are the same string.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterReplace<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
    flat_params: JObjectArray<'local>,
    // A `ScreenTransition` enum number; `0` means UNSPECIFIED.
    transition: jint,
) {
    let path_str = jstring_to_rust_string(&mut env, path);

    let params: Vec<RouteParam> = jarray_to_pairs(&mut env, &flat_params)
        .into_iter()
        .map(|(key, value)| RouteParam { key, value })
        .collect();
    ROUTER_HANDLES.with(handle, |r| {
        let _ = r.replace(path_str, params, transition);
    });
}

/// `Router::has_route`.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterHasRoute<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
) -> jboolean {
    let path_str = jstring_to_rust_string(&mut env, path);
    jboolean::from(ROUTER_HANDLES.with(handle, |r| r.has_route(path_str)).unwrap_or(false))
}

/// `Router::seed_root`.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterSeedRoot<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
) {
    let path_str = jstring_to_rust_string(&mut env, path);
    ROUTER_HANDLES.with(handle, |r| r.seed_root(path_str));
}

/// `Router::push_layout` (or `replace_layout` when `replace`). Unlike `nativeRouterPush`, reports
/// whether the navigation was queued.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterPushLayout<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
    layout_bytes: JByteArray<'local>,
    flat_params: JObjectArray<'local>,
    transition: jint,
    replace: jboolean,
) -> jboolean {
    let path_str = jstring_to_rust_string(&mut env, path);
    let bytes = jbytearray_to_vec(&mut env, &layout_bytes);
    let params: Vec<RouteParam> = jarray_to_pairs(&mut env, &flat_params)
        .into_iter()
        .map(|(key, value)| RouteParam { key, value })
        .collect();
    let queued = ROUTER_HANDLES.with(handle, |r| {
        if replace != 0 {
            r.replace_layout(path_str, bytes, params, transition)
        } else {
            r.push_layout(path_str, bytes, params, transition)
        }
    });
    match queued {
        Some(Ok(())) => jboolean::from(true),
        Some(Err(e)) => {
            log_error!("Aether JNI: router push_layout failed: {:?}", e);
            jboolean::from(false)
        }
        None => jboolean::from(false),
    }
}

/// Not a critical native: `reload` takes the router's command-queue mutex, and
/// a critical native that blocks holds up GC suspension for the whole process.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterReload<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    ROUTER_HANDLES.with(handle, |r| {
        let _ = r.reload();
    });
}

/// `Router::pop` has existed since the router was written but had no JNI
/// export, so Android could never reach it -- which is half the reason
/// `router.back()` did nothing on that platform.
///
/// Not a critical native, for the same locking reason as `nativeRouterReload`.
#[no_mangle]
pub unsafe extern "system" fn nativeRouterPop<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    ROUTER_HANDLES.with(handle, |r| {
        // Popping the root screen is an error the caller cannot usefully act
        // on: the user pressing back on the first screen is normal, not
        // exceptional.
        let _ = r.pop();
    });
}

#[no_mangle]
pub unsafe extern "system" fn nativeRouterBootstrapNavigation<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    initial_route: JString<'local>,
) {
    let route_str = jstring_to_rust_string(&mut env, initial_route);
    let result = ROUTER_HANDLES.with(handle, |r| r.bootstrap_navigation(route_str));
    match result {
        Some(Err(e)) => throw_java(
            &mut env,
            "java/lang/RuntimeException",
            &format!("Bootstrap navigation failed: {:?}", e),
        ),
        None => throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "bootstrapNavigation on a destroyed Router",
        ),
        Some(Ok(())) => {}
    }
}

// =============================================================================
// AetherHostState JNI Implementation (Do JNI Right!)
// =============================================================================

/// Allocates a viewport and returns its handle.
///
/// Not a critical native: `AetherHostState::new` allocates. Returns
/// `INVALID_HANDLE` if the table is full, which makes the Kotlin constructor
/// throw.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateCreate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    VIEWPORT_HANDLES.insert(std::sync::Arc::new(AetherHostState::new()))
}

pub(crate) fn defer_viewport_drop(resources: Box<dyn Send + 'static>) {
    if std::thread::current().name() == Some("aether-native-reaper") {
        drop(resources);
        crate::release_freed_pages_to_os();
        return;
    }
    static DROP_TX: std::sync::OnceLock<std::sync::mpsc::SyncSender<Box<dyn Send + 'static>>> =
        std::sync::OnceLock::new();
    let tx = DROP_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Box<dyn Send + 'static>>(256);
        let _ = std::thread::Builder::new().name("aether-vp-reaper".into()).spawn(move || {
            while let Ok(item) = rx.recv() {
                drop(item);
                while let Ok(next) = rx.try_recv() {
                    drop(next);
                }
                crate::release_freed_pages_to_os();
            }
        });
        tx
    });
    let _ = tx.try_send(resources);
}

/// Releases the viewport handle.
///
/// Not a critical native: dropping the last reference runs `Drop` for the whole
/// viewport, including any registered listener's `GlobalRef`, and
/// `DeleteGlobalRef` is a JNI call. Pure-Rust arena and binding structures are
/// moved to a background reaper thread so the UI thread does not pay for
/// deallocating `UpbNodeTree` arenas or `SolveCache` entries during unmount.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    if let Some(vp) = VIEWPORT_HANDLES.remove(handle) {
        let heavy = vp.take_heavy_resources_for_drop();
        drop(vp);
        defer_viewport_drop(heavy);
    }
}

/// Clones the viewport's current `Arc<UpbNodeTree>` into a new lightweight viewport handle so an
/// outgoing screen can continue reading its UPB arena during an `AnimatedContent` transition after
/// the main viewport replaces its tree. Returns `0` if `handle` is stale or has no mounted tree.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateSnapshotRenderTree<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jlong {
    let snapshot = VIEWPORT_HANDLES.with(handle, |vp| {
        if vp.render_tree.load().is_some() {
            Some(std::sync::Arc::new(vp.snapshot_render_tree()))
        } else {
            None
        }
    });
    match snapshot.flatten() {
        Some(arc) => VIEWPORT_HANDLES.insert(arc),
        None => 0,
    }
}

/// Binds a state store to a viewport.
///
/// Plain native. Both handle lookups are lock-free -- `get` and `with` are a
/// bounds check and a few `Acquire` loads over an `ArcSwapOption`, with the
/// generation re-checked after the value load; only `insert` and `remove` take
/// the table's `allocator` mutex. The reason this cannot be a critical or even
/// a fast native is what `set_state_store` does: installing the new `Arc`
/// releases the one already in the slot, and if that was the last reference the
/// `StateStore` destructor runs here and releases its listeners' `GlobalRef`s.
/// `DeleteGlobalRef` is a JNI call.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateSetStateStore<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    state_store_handle: jlong,
) {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        log_error!("Aether JNI: setStateStore got an unresolvable StateStore handle");
        return;
    };
    VIEWPORT_HANDLES.with(viewport_handle, |viewport| viewport.set_state_store(state_store));
}

/// Tags the viewport with a developer host session's native asset scope (0
/// for the host app). Plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateSetNativeAssetScope<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    scope: jlong,
) {
    VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.set_native_asset_scope(scope as u64));
}

/// Parses a layout blob and rebuilds the viewport's tree.
///
/// Plain native: parses up to `SECURITY_MAX_LAYOUT_PROTO_BYTES` and builds the
/// entire node tree. Was `@FastNative`, which blocked GC for the whole parse.
///
/// The `convert_byte_array` below copies the whole blob out of the Java heap,
/// and that copy is deliberate. The alternative is
/// `ByteBuffer.allocateDirect` plus `GetDirectBufferAddress`, which is the
/// right answer when the bytes are *produced* into the buffer -- mapped with
/// `FileChannel.map`, or read off a socket straight into it. Nothing here
/// produces them that way. Every caller already holds an ordinary heap
/// `byte[]`: the SSE path builds one with `String.toByteArray()` from a JSON
/// field, the lazy sub-layout path with `InputStream.readBytes()`, and the
/// tests with `UIScreen.toByteArray()`. Copying one of those into a direct
/// buffer so that native can avoid copying it is a copy either way, plus an
/// `allocateDirect` -- which zeroes its region and is markedly more expensive
/// than the array allocation it replaces -- so it would be a net loss.
///
/// This is the only parse of the envelope: the core ingests the inline tokens
/// and stylesheet here, so Java never reads the blob itself. It becomes worth
/// revisiting only if a producer appears that can write into a direct buffer,
/// at which point `apply_serialized_layout` needs no change at all -- it
/// already takes a `&[u8]`, which is exactly what `GetDirectBufferAddress` and
/// a length can be turned into.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplySerializedLayout<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    layout_bytes: JByteArray<'local>,
    viewport_handle: jlong,
    state_store_handle: jlong,
) {
    let Some(viewport_state) = VIEWPORT_HANDLES.get(viewport_handle) else {
        throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "applySerializedLayout on a destroyed AetherHostState",
        );
        return;
    };
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "applySerializedLayout with a destroyed StateStore",
        );
        return;
    };

    let bytes = jbytearray_to_vec(&mut env, &layout_bytes);
    match crate::upb_parser::apply_serialized_layout(&bytes, &viewport_state, state_store, None) {
        Ok(title) => {
            aether_debug!("Aether: applied serialized layout title='{}'", title);
        }
        Err(e) => {
            log_error!("Aether: failed to apply serialized layout: {:?}", e);
        }
    }
}

/// Runs one pass of the viewport's lifecycle scopes against the store
/// (`AetherHostState::lifecycle_pass`, STATE_SEMANTICS.md §11.1): the transitions
/// and their actions as a cursor buffer, or null when no guard moved.
///
/// Plain native: evaluates every guard and allocates the returned array.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateLifecyclePass<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    state_store_handle: jlong,
) -> jbyteArray {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.lifecycle_pass(state_store))
        .unwrap_or_default();
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    bytes_to_jbytearray(&mut env, &bytes)
}

/// The screen is leaving: the live scopes' teardowns, deepest first
/// (`AetherHostState::lifecycle_leave`), or null when there are none. Every
/// scope counts as unmounted afterwards.
///
/// Plain native: allocates the returned array.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateLifecycleLeave<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
) -> jbyteArray {
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.lifecycle_leave())
        .unwrap_or_default();
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    bytes_to_jbytearray(&mut env, &bytes)
}

/// Whether the viewport's screen has lifecycle scopes. Plain native: takes the
/// viewport's lifecycle mutex.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateLifecycleHasScopes<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
) -> jboolean {
    let has = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.lifecycle_has_scopes())
        .unwrap_or(false);
    jboolean::from(has)
}

// -----------------------------------------------------------------------------
// MCP App embeds (`crate::mcp_apps`). All plain natives: they take the viewport's
// `mcp_apps` mutex, evaluate CEL or parse JSON, and allocate what they return.
// -----------------------------------------------------------------------------

/// A Rust string as a Java string, or null when empty.
fn non_empty_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    if s.is_empty() {
        return std::ptr::null_mut();
    }
    rust_str_to_jstring(env, s)
}

/// A byte buffer as a Java `byte[]`, or null when empty.
fn non_empty_jbytes(env: &mut JNIEnv, bytes: &[u8]) -> jbyteArray {
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    bytes_to_jbytearray(env, bytes)
}

/// Whether the viewport's screen has MCP App embeds (`AetherHostState::mcp_app_has_embeds`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppHasEmbeds<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
) -> jboolean {
    let has = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_has_embeds())
        .unwrap_or(false);
    jboolean::from(has)
}

/// The screen's embed table (`AetherHostState::mcp_app_embeds`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppEmbeds<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
) -> jbyteArray {
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_embeds())
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// The embed's current `ui://` URI (`AetherHostState::mcp_app_uri`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppUri<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    state_store_handle: jlong,
) -> jstring {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let id = jstring_to_rust_string(&mut env, embed_id);
    let uri = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_uri(id, state_store))
        .unwrap_or_default();
    non_empty_jstring(&mut env, &uri)
}

/// The embed's action for `trigger`, with `$event` bound (`AetherHostState::mcp_app_actions`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppActions<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    trigger: JString<'local>,
    event_json: JString<'local>,
) -> jbyteArray {
    let id = jstring_to_rust_string(&mut env, embed_id);
    let trigger = jstring_to_rust_string(&mut env, trigger);
    let event = jstring_to_rust_string(&mut env, event_json);
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_actions(id, trigger, event))
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// Starts the embed's bridge session over (`AetherHostState::mcp_app_reset_session`): the
/// teardown request for the old document, or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppResetSession<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
) -> jstring {
    let id = jstring_to_rust_string(&mut env, embed_id);
    let teardown = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_reset_session(id))
        .unwrap_or_default();
    non_empty_jstring(&mut env, &teardown)
}

/// Handles one message from an embed's app
/// (`AetherHostState::mcp_app_handle_message_encoded`), or null for an unknown viewport.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppHandleMessage<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    message: JString<'local>,
    theme: JString<'local>,
    client_version: JString<'local>,
) -> jbyteArray {
    let id = jstring_to_rust_string(&mut env, embed_id);
    let message = jstring_to_rust_string(&mut env, message);
    let theme = jstring_to_rust_string(&mut env, theme);
    let version = jstring_to_rust_string(&mut env, client_version);
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.mcp_app_handle_message_encoded(id, message, theme, version)
        })
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// The reply to a `tools/call` whose actions ran (`AetherHostState::mcp_app_complete_tool_call`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppCompleteToolCall<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    state_store_handle: jlong,
    tool_call_id: JString<'local>,
    event_json: JString<'local>,
) -> jstring {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let id = jstring_to_rust_string(&mut env, embed_id);
    let call = jstring_to_rust_string(&mut env, tool_call_id);
    let event = jstring_to_rust_string(&mut env, event_json);
    let reply = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.mcp_app_complete_tool_call(id, state_store, call, event)
        })
        .unwrap_or_default();
    non_empty_jstring(&mut env, &reply)
}

/// The notifications a ready app has not seen yet
/// (`AetherHostState::mcp_app_pending_notifications`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppPendingNotifications<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    state_store_handle: jlong,
    theme: JString<'local>,
) -> jbyteArray {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let id = jstring_to_rust_string(&mut env, embed_id);
    let theme = jstring_to_rust_string(&mut env, theme);
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.mcp_app_pending_notifications(id, state_store, theme)
        })
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// Checks a resolver's answer (`mcp_apps::mcp_app_validate_resolution`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppValidateResolution<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    body: JString<'local>,
    status: jint,
    base_url: JString<'local>,
    from_host_function: jboolean,
) -> jbyteArray {
    let body = jstring_to_rust_string(&mut env, body);
    let base = jstring_to_rust_string(&mut env, base_url);
    let bytes =
        crate::mcp_apps::mcp_app_validate_resolution(body, status, base, from_host_function != 0);
    non_empty_jbytes(&mut env, &bytes)
}

/// The resolver URL of an embed (`mcp_apps::mcp_app_resolve_request_url`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppResolveRequestUrl<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    base_url: JString<'local>,
    uri: JString<'local>,
    server: JString<'local>,
) -> jstring {
    let base = jstring_to_rust_string(&mut env, base_url);
    let uri = jstring_to_rust_string(&mut env, uri);
    let server = jstring_to_rust_string(&mut env, server);
    let url = crate::mcp_apps::mcp_app_resolve_request_url(base, uri, server);
    non_empty_jstring(&mut env, &url)
}

/// Negotiated `accept` query token for an embed (`AetherHostState::mcp_app_accept`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppAccept<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
) -> jstring {
    let id = jstring_to_rust_string(&mut env, embed_id);
    let accept = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.mcp_app_accept(id))
        .unwrap_or_default();
    non_empty_jstring(&mut env, &accept)
}

/// The resolver URL of an embed with format negotiation
/// (`mcp_apps::mcp_app_resolve_request_url_with_accept`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppResolveRequestUrlWithAccept<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    base_url: JString<'local>,
    uri: JString<'local>,
    server: JString<'local>,
    accept: JString<'local>,
) -> jstring {
    let base = jstring_to_rust_string(&mut env, base_url);
    let uri = jstring_to_rust_string(&mut env, uri);
    let server = jstring_to_rust_string(&mut env, server);
    let accept = jstring_to_rust_string(&mut env, accept);
    let url = crate::mcp_apps::mcp_app_resolve_request_url_with_accept(base, uri, server, accept);
    non_empty_jstring(&mut env, &url)
}

/// Checks a resolver's answer with format negotiation
/// (`mcp_apps::mcp_app_validate_resolution_with_accept`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppValidateResolutionWithAccept<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    body: JString<'local>,
    status: jint,
    base_url: JString<'local>,
    from_host_function: jboolean,
    accept: JString<'local>,
) -> jbyteArray {
    let body = jstring_to_rust_string(&mut env, body);
    let base = jstring_to_rust_string(&mut env, base_url);
    let accept = jstring_to_rust_string(&mut env, accept);
    let bytes = crate::mcp_apps::mcp_app_validate_resolution_with_accept(
        body,
        status,
        base,
        from_host_function != 0,
        accept,
    );
    non_empty_jbytes(&mut env, &bytes)
}

/// Checks outbound `url` against W3C CSP3 `connectDomains` (`mcp_apps::mcp_app_check_connect_url`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppCheckConnectUrl<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    url: JString<'local>,
    connect_domains: JObjectArray<'local>,
) -> jboolean {
    let url = jstring_to_rust_string(&mut env, url);
    let domains = jarray_to_strings(&mut env, &connect_domains);
    jboolean::from(crate::mcp_apps::mcp_app_check_connect_url(url, domains))
}

/// Initializes an isolated child `StateStore` for a native `.pb` `<McpApp>` embed
/// (`AetherHostState::mcp_app_init_guest_store`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn nativeViewportStateMcpAppInitGuestStore<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    parent_store_handle: jlong,
    guest_store_handle: jlong,
    namespace: JString<'local>,
    theme: JString<'local>,
    trusted: jboolean,
    connect_domains: JObjectArray<'local>,
) {
    let (Some(parent_store), Some(guest_store)) =
        (STATE_STORE_HANDLES.get(parent_store_handle), STATE_STORE_HANDLES.get(guest_store_handle))
    else {
        return;
    };
    let id = jstring_to_rust_string(&mut env, embed_id);
    let namespace = jstring_to_rust_string(&mut env, namespace);
    let theme = jstring_to_rust_string(&mut env, theme);
    let domains = jarray_to_strings(&mut env, &connect_domains);
    let _ = VIEWPORT_HANDLES.with(viewport_handle, |viewport| {
        viewport.mcp_app_init_guest_store(
            id,
            parent_store,
            guest_store,
            namespace,
            theme,
            trusted != 0,
            domains,
        );
    });
}

/// Synchronizes `mcp.*` keys onto `guest_store_handle`
/// (`AetherHostState::mcp_app_sync_guest_store`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMcpAppSyncGuestStore<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    embed_id: JString<'local>,
    parent_store_handle: jlong,
    guest_store_handle: jlong,
    theme: JString<'local>,
) -> jboolean {
    let (Some(parent_store), Some(guest_store)) =
        (STATE_STORE_HANDLES.get(parent_store_handle), STATE_STORE_HANDLES.get(guest_store_handle))
    else {
        return 0;
    };
    let id = jstring_to_rust_string(&mut env, embed_id);
    let theme = jstring_to_rust_string(&mut env, theme);
    let changed = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.mcp_app_sync_guest_store(id, parent_store, guest_store, theme)
        })
        .unwrap_or(false);
    jboolean::from(changed)
}

/// Whether the viewport's screen declares agent tools (`AetherHostState::agent_tools_has_tools`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolsHasTools<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
) -> jboolean {
    let has = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.agent_tools_has_tools())
        .unwrap_or(false);
    jboolean::from(has)
}

/// The screen's tool catalog, JSON (`AetherHostState::agent_tools_catalog`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolsCatalog<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    state_store_handle: jlong,
) -> jstring {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let json = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.agent_tools_catalog(state_store))
        .unwrap_or_default();
    non_empty_jstring(&mut env, &json)
}

/// The screen's tool catalog in cursor form (`AetherHostState::agent_tools_catalog_encoded`), or
/// null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolsCatalogEncoded<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    state_store_handle: jlong,
) -> jbyteArray {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.agent_tools_catalog_encoded(state_store))
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// Prepares an agent's call of a tool (`AetherHostState::agent_tool_prepare_invocation`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolPrepareInvocation<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    name: JString<'local>,
    args_json: JString<'local>,
    state_store_handle: jlong,
) -> jbyteArray {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let name = jstring_to_rust_string(&mut env, name);
    let args = jstring_to_rust_string(&mut env, args_json);
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.agent_tool_prepare_invocation(name, args, state_store)
        })
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// A tool's result once its action ran (`AetherHostState::agent_tool_evaluate_result`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolEvaluateResult<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    name: JString<'local>,
    event_json: JString<'local>,
    state_store_handle: jlong,
) -> jstring {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let name = jstring_to_rust_string(&mut env, name);
    let event = jstring_to_rust_string(&mut env, event_json);
    let result = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| {
            viewport.agent_tool_evaluate_result(name, event, state_store)
        })
        .unwrap_or_default();
    non_empty_jstring(&mut env, &result)
}

/// The submitted arguments and result of a form-linked tool the user submitted
/// (`AetherHostState::agent_tool_submission`), or null.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAgentToolSubmission<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    name: JString<'local>,
    event_json: JString<'local>,
    state_store_handle: jlong,
) -> jbyteArray {
    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        return std::ptr::null_mut();
    };
    let name = jstring_to_rust_string(&mut env, name);
    let event = jstring_to_rust_string(&mut env, event_json);
    let bytes = VIEWPORT_HANDLES
        .with(viewport_handle, |viewport| viewport.agent_tool_submission(name, event, state_store))
        .unwrap_or_default();
    non_empty_jbytes(&mut env, &bytes)
}

/// The length header of a streamed layout's next frame
/// (`layout_stream::layout_stream_frame_header`): `-1` incomplete, `-2` malformed, otherwise
/// `(header_len << 32) | payload_len`. The client passes at most the first 10 bytes it holds.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateLayoutStreamFrameHeader<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    prefix: JByteArray<'local>,
) -> jlong {
    let bytes = jbytearray_to_vec(&mut env, &prefix);
    crate::layout_stream::layout_stream_frame_header_of(&bytes)
}

/// Applies a serialized `TreePatches` batch and returns the handles of the
/// nodes whose fields or child run changed -- the exact set the renderer has
/// to invalidate.
///
/// One `byte[]` crosses the boundary and the core parses it zero-copy into
/// typed nodes, so a patch costs no per-attribute marshalling. A root insert
/// or root removal swaps the tree instead of editing it; the host detects that
/// by comparing the tree generation around the call. Null means the viewport
/// is gone, the batch failed to apply (logged), or the JVM refused the array.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyTreePatches<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    patches: JByteArray<'local>,
) -> jlongArray {
    let bytes = jbytearray_to_vec(&mut env, &patches);
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_tree_patches(bytes)) {
        Some(Ok(changed)) => handles_to_jlongarray(&mut env, &changed),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyTreePatches failed: {:?}", e);
            std::ptr::null_mut()
        }
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetRootNodeId<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jstring {
    let root_opt = VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.root_node_id.lock_recover().clone())
        .flatten();
    match root_opt {
        Some(id) => rust_str_to_jstring(&mut env, &id),
        None => std::ptr::null_mut(),
    }
}

/// Serializes the subtree rooted at the node with authored id `node_id`, as
/// rendered. Used by the Kotlin router to re-root a route's subtree as its
/// own screen, so the children must come from the slot table, not from the
/// proto's `children` field (stale for any run an edit has replaced).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetNodeProto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    node_id: JString<'local>,
) -> jbyteArray {
    let id_str = jstring_to_rust_string(&mut env, node_id);

    let maybe_bytes = VIEWPORT_HANDLES
        .with(handle, |viewport| {
            viewport.render_tree.load().as_ref().and_then(|t| {
                t.subtree(t.find_by_id(&id_str))
                    .and_then(|node| ::protobuf::Serialize::serialize(&node).ok())
            })
        })
        .flatten();

    if let Some(bytes) = maybe_bytes {
        return bytes_to_jbytearray(&mut env, &bytes);
    }
    std::ptr::null_mut()
}

/// Serializes a `UIScreen` envelope whose `root_node` is the subtree rooted at
/// `node_id` with `screen_id` and `title` set, so the Kotlin router can register
/// or mount an inline route without constructing Java protobuf classes.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetRouteEnvelope<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    node_id: JString<'local>,
    screen_id: JString<'local>,
    title: JString<'local>,
) -> jbyteArray {
    let id_str = jstring_to_rust_string(&mut env, node_id);
    let sid_str = jstring_to_rust_string(&mut env, screen_id);
    let title_str = jstring_to_rust_string(&mut env, title);

    let maybe_bytes = VIEWPORT_HANDLES
        .with(handle, |viewport| {
            viewport.render_tree.load().as_ref().and_then(|t| {
                t.subtree(t.find_by_id(&id_str)).and_then(|node| {
                    let mut screen = ::layout_rust_proto::UIScreen::new();
                    screen.set_screen_id(&sid_str);
                    if !title_str.is_empty() {
                        screen.set_title(&title_str);
                    }
                    screen.set_root(node);
                    ::protobuf::Serialize::serialize(&screen).ok()
                })
            })
        })
        .flatten();

    if let Some(bytes) = maybe_bytes {
        return bytes_to_jbytearray(&mut env, &bytes);
    }
    std::ptr::null_mut()
}

#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetThemeVariable<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
) -> jstring {
    let key_str = jstring_to_rust_string(&mut env, key);
    let value =
        VIEWPORT_HANDLES.with(handle, |viewport| viewport.get_theme_variable(key_str)).flatten();
    match value {
        Some(val) => rust_str_to_jstring(&mut env, &val),
        None => std::ptr::null_mut(),
    }
}

/// Mints a `long[]` holding `handles`, or null if the JVM refuses the
/// allocation (in which case the failure has already been reported).
pub(crate) fn handles_to_jlongarray(env: &mut JNIEnv, handles: &[i64]) -> jlongArray {
    let array = match env.new_long_array(handles.len() as jsize) {
        Ok(array) => array,
        Err(e) => {
            report_jni_failure(env, "new_long_array(changed handles)", &e);
            return std::ptr::null_mut();
        }
    };
    if !handles.is_empty() {
        if let Err(e) = env.set_long_array_region(&array, 0, handles) {
            report_jni_failure(env, "set_long_array_region(changed handles)", &e);
            return std::ptr::null_mut();
        }
    }
    array.into_raw()
}

std::thread_local! {
    static OVERFLOW_CHANGED_HANDLES: std::cell::RefCell<Vec<i64>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Copies up to `out.length` elements of `handles` into caller-supplied `out`
/// and returns `handles.len() as jint` (or `-1` on failure). When `handles.len()`
/// fits in `out`, zero JVM arrays are allocated across JNI. When `handles.len()`
/// exceeds `out.length`, the truncated tail is parked in `OVERFLOW_CHANGED_HANDLES`
/// on the calling thread for `nativeViewportStateTakeOverflowChangedHandles`.
pub(crate) fn write_handles_into_jlongarray(
    env: &mut JNIEnv,
    handles: &[i64],
    out: &JLongArray,
) -> jint {
    OVERFLOW_CHANGED_HANDLES.with(|cell| cell.borrow_mut().clear());
    if handles.is_empty() {
        return 0;
    }
    if out.is_null() {
        OVERFLOW_CHANGED_HANDLES.with(|cell| *cell.borrow_mut() = handles.to_vec());
        return handles.len() as jint;
    }
    let cap = match env.get_array_length(out) {
        Ok(len) if len >= 0 => len as usize,
        Ok(_) => 0,
        Err(e) => {
            report_jni_failure(env, "get_array_length(out handles)", &e);
            return -1;
        }
    };
    let copy_len = handles.len().min(cap);
    if let Some(prefix) = handles.get(..copy_len) {
        if !prefix.is_empty() {
            if let Err(e) = env.set_long_array_region(out, 0, prefix) {
                report_jni_failure(env, "set_long_array_region(out handles)", &e);
                return -1;
            }
        }
    }
    if handles.len() > copy_len {
        if let Some(tail) = handles.get(copy_len..) {
            OVERFLOW_CHANGED_HANDLES.with(|cell| *cell.borrow_mut() = tail.to_vec());
        }
    }
    handles.len() as jint
}

/// Drains any tail changed node handles parked on the calling thread when the
/// preceding `nativeApply*Into` call exceeded the caller's scratch array.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateTakeOverflowChangedHandles<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlongArray {
    let tail = OVERFLOW_CHANGED_HANDLES.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
    handles_to_jlongarray(&mut env, &tail)
}

/// Applies a batch of state writes and returns the handles of the nodes whose
/// fields or child run changed -- the exact set the renderer has to
/// invalidate.
///
/// The tree keeps its generation across this call, so every handle the host
/// already holds stays valid and the returned `long[]` is the whole delta. An
/// empty array means nothing bound to the written keys changed; null means the
/// viewport is gone, the state store was never attached, or the JVM refused
/// the array.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyDataUpdate<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    data_array: JObjectArray<'local>,
) -> jlongArray {
    let updates =
        with_local_frame(&mut env, 16, None, |env| Some(jarray_to_hashmap(env, data_array)));
    let Some(updates) = updates else {
        return std::ptr::null_mut();
    };
    let outcome =
        VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_data_update_handles(updates));
    match outcome {
        Some(Ok(changed)) => handles_to_jlongarray(&mut env, &changed),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyDataUpdate failed: {:?}", e);
            std::ptr::null_mut()
        }
        None => std::ptr::null_mut(),
    }
}

/// Applies a batch of state writes and writes changed handles into caller-supplied
/// `out_handles`, returning the number of changed handles (or `-1` on error).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyDataUpdateInto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    data_array: JObjectArray<'local>,
    out_handles: JLongArray<'local>,
) -> jint {
    let updates =
        with_local_frame(&mut env, 16, None, |env| Some(jarray_to_hashmap(env, data_array)));
    let Some(updates) = updates else {
        return -1;
    };
    let outcome =
        VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_data_update_handles(updates));
    match outcome {
        Some(Ok(changed)) => write_handles_into_jlongarray(&mut env, &changed, &out_handles),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyDataUpdateInto failed: {:?}", e);
            -1
        }
        None => -1,
    }
}

/// Writes a single `f64` state key and writes changed node handles into `out_handles`.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyStateFloatInto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: jdouble,
    out_handles: JLongArray<'local>,
) -> jint {
    if key.is_null() {
        return 0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let outcome = VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.apply_state_float_handles(key_str, value));
    match outcome {
        Some(Ok(changed)) => write_handles_into_jlongarray(&mut env, &changed, &out_handles),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyStateFloatInto failed: {:?}", e);
            -1
        }
        None => -1,
    }
}

/// Writes a single `bool` state key and writes changed node handles into `out_handles`.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyStateBooleanInto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: jboolean,
    out_handles: JLongArray<'local>,
) -> jint {
    if key.is_null() {
        return 0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let outcome = VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.apply_state_boolean_handles(key_str, value != 0));
    match outcome {
        Some(Ok(changed)) => write_handles_into_jlongarray(&mut env, &changed, &out_handles),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyStateBooleanInto failed: {:?}", e);
            -1
        }
        None => -1,
    }
}

/// Writes a single `String` state key and writes changed node handles into `out_handles`.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyStateStringInto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    value: JString<'local>,
    out_handles: JLongArray<'local>,
) -> jint {
    if key.is_null() {
        return 0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let val_str = jstring_to_rust_string(&mut env, value);
    let outcome = VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.apply_state_string_handles(key_str, val_str));
    match outcome {
        Some(Ok(changed)) => write_handles_into_jlongarray(&mut env, &changed, &out_handles),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyStateStringInto failed: {:?}", e);
            -1
        }
        None => -1,
    }
}

/// Appends a UTF-8 `chunk` onto `key` in place and writes changed node handles into `out_handles`.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateAppendStateStringInto<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    key: JString<'local>,
    chunk: JString<'local>,
    out_handles: JLongArray<'local>,
) -> jint {
    if key.is_null() || chunk.is_null() {
        return 0;
    }
    let key_str = jstring_to_rust_string(&mut env, key);
    let chunk_str = jstring_to_rust_string(&mut env, chunk);
    if chunk_str.is_empty() {
        return 0;
    }
    let outcome = VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.append_state_string_handles(key_str, chunk_str));
    match outcome {
        Some(Ok(changed)) => write_handles_into_jlongarray(&mut env, &changed, &out_handles),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeAppendStateStringInto failed: {:?}", e);
            -1
        }
        None => -1,
    }
}

/// Whether reconciling `keys` is cheap enough to run on the UI thread
/// ([`AetherHostState::can_apply_keys_inline`]). Never blocks: a contended
/// binding table answers `false`. A dead viewport or unreadable array answers
/// `false` too, which sends the host down its background path.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateCanApplyKeysInline<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    keys_array: JObjectArray<'local>,
) -> jboolean {
    let keys =
        with_local_frame(&mut env, 16, None, |env| Some(jarray_to_strings(env, &keys_array)));
    let Some(keys) = keys else {
        return jni::sys::JNI_FALSE;
    };
    let inline = VIEWPORT_HANDLES.with(handle, |viewport| viewport.can_apply_keys_inline(&keys));
    if inline == Some(true) {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

/// Reconciles the tree with state keys that already changed in the store
/// (the keys a host polled with `pollStateChanges`), writing nothing, and
/// returns the handles to invalidate (the same contract as
/// `nativeApplyDataUpdate`).
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyChangedKeys<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    keys_array: JObjectArray<'local>,
) -> jlongArray {
    let keys =
        with_local_frame(&mut env, 16, None, |env| Some(jarray_to_strings(env, &keys_array)));
    let Some(keys) = keys else {
        return std::ptr::null_mut();
    };
    let outcome =
        VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_changed_keys_handles(keys));
    match outcome {
        Some(Ok(changed)) => handles_to_jlongarray(&mut env, &changed),
        Some(Err(e)) => {
            log_error!("Aether JNI: nativeApplyChangedKeys failed: {:?}", e);
            std::ptr::null_mut()
        }
        None => std::ptr::null_mut(),
    }
}

/// Makes `dark` the active color scheme and restyles the mounted tree for it
/// (`AetherHostState::apply_color_scheme`). Returns the handles of the nodes whose paint
/// changed (the same contract as `nativeApplyChangedKeys`); null when the viewport is gone.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyColorScheme<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    dark: jboolean,
) -> jlongArray {
    let dark = dark != jni::sys::JNI_FALSE;
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_color_scheme(dark)) {
        Some(changed) => handles_to_jlongarray(&mut env, &changed),
        None => std::ptr::null_mut(),
    }
}

/// Turns high contrast on or off and restyles the mounted tree for it
/// (`AetherHostState::apply_contrast`). Returns the handles of the nodes whose paint changed;
/// null when the viewport is gone.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateApplyContrast<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    high: jboolean,
) -> jlongArray {
    let high = high != jni::sys::JNI_FALSE;
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.apply_contrast(high)) {
        Some(changed) => handles_to_jlongarray(&mut env, &changed),
        None => std::ptr::null_mut(),
    }
}

/// Makes viewport `handle`'s root inherit the text properties in effect for the children of
/// `node_handle` in viewport `parent_handle` (`AetherHostState::inherit_text_from`): a lazy
/// view's layout inherits from the lazy view, as on the web. Returns the handles of the nodes
/// whose style changed; null when either viewport is gone.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateInheritTextFrom<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    parent_handle: jlong,
    node_handle: jlong,
) -> jlongArray {
    let Some(parent) = VIEWPORT_HANDLES.get(parent_handle) else {
        return std::ptr::null_mut();
    };
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.inherit_text_from(parent, node_handle))
    {
        Some(changed) => handles_to_jlongarray(&mut env, &changed),
        None => std::ptr::null_mut(),
    }
}

/// Re-runs the class cascade over the mounted classed nodes against the
/// stylesheet resolver's current contents; the host calls it after a
/// stylesheet that arrived later than the layout has been loaded. Returns
/// the handles the renderer has to invalidate (the same contract as
/// `nativeApplyDataUpdate`); null means the viewport is gone or the JVM
/// refused the array.
/// Sets the initial window of the repeaters the host may virtualize
/// (`AetherHostState::set_repeater_window`); 0 or less mounts every item.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateSetRepeaterWindow<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    window: jint,
) {
    let window = usize::try_from(window).unwrap_or(0);
    VIEWPORT_HANDLES.with(handle, |viewport| viewport.set_repeater_window(window));
}

/// How many items the repeater at `node_handle` leaves unmounted
/// (`AetherHostState::repeater_pending`), saturated to `jint`; 0 when the
/// viewport is gone or the node is not a windowed repeater.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateRepeaterPending<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    node_handle: jlong,
) -> jint {
    VIEWPORT_HANDLES
        .with(handle, |viewport| viewport.repeater_pending(node_handle))
        .map_or(0, |pending| jint::try_from(pending).unwrap_or(jint::MAX))
}

/// Mounts `more` further items of the windowed repeater at `node_handle`,
/// every remaining item when `more` is negative
/// (`AetherHostState::materialize_repeater`). Returns the handles to
/// invalidate, like `nativeApplyChangedKeys`; null when the viewport is gone.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateMaterializeRepeater<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    node_handle: jlong,
    more: jint,
) -> jlongArray {
    let more = usize::try_from(more).unwrap_or(usize::MAX);
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.materialize_repeater(node_handle, more))
    {
        Some(changed) => handles_to_jlongarray(&mut env, &changed),
        None => std::ptr::null_mut(),
    }
}

/// Mounts windowed-repeater rows until `target_id` exists plus `lookahead` more
/// (`AetherHostState::reveal_id`), so a scroll-to-id can reach an unmounted row.
/// Returns the handles to invalidate (empty when nothing mounted); null when the
/// viewport is gone.
#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateRevealId<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    target_id: JString<'local>,
    lookahead: jint,
) -> jlongArray {
    let target = jstring_to_rust_string(&mut env, target_id);
    let lookahead = usize::try_from(lookahead).unwrap_or(0);
    match VIEWPORT_HANDLES.with(handle, |viewport| viewport.reveal_id(&target, lookahead)) {
        Some(changed) => handles_to_jlongarray(&mut env, &changed),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetTitle<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jstring {
    let title = VIEWPORT_HANDLES.with(handle, |viewport| viewport.get_title()).unwrap_or_default();
    rust_str_to_jstring(&mut env, &title)
}

#[no_mangle]
pub unsafe extern "system" fn nativeViewportStateGetScriptModule<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jstring {
    let script =
        VIEWPORT_HANDLES.with(handle, |viewport| viewport.get_script_module()).unwrap_or_default();
    rust_str_to_jstring(&mut env, &script)
}

// =============================================================================
// Top-Level Background Derivation JNI Implementations
// =============================================================================

/// Derives a layout off the UI thread and stores it in the cache.
///
/// Plain native: a full layout derivation pass.
#[no_mangle]
pub unsafe extern "system" fn nativePreDeriveLayout<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    target_path: JString<'local>,
    template_id: JString<'local>,
    data_payload: JByteArray<'local>,
    state_store_handle: jlong,
    layout_cache_handle: jlong,
) {
    let target_str = jstring_to_rust_string(&mut env, target_path);
    let template_str = jstring_to_rust_string(&mut env, template_id);
    let bytes = jbytearray_to_vec(&mut env, &data_payload);

    let Some(state_store) = STATE_STORE_HANDLES.get(state_store_handle) else {
        log_error!("Aether JNI: preDeriveLayout got an unresolvable StateStore handle");
        return;
    };
    let Some(layout_cache) = LAYOUT_CACHE_HANDLES.get(layout_cache_handle) else {
        log_error!("Aether JNI: preDeriveLayout got an unresolvable LayoutCache handle");
        return;
    };

    let _ = crate::pre_derive_layout(target_str, template_str, bytes, state_store, layout_cache);
}

#[no_mangle]
pub unsafe extern "system" fn nativeLoadPreDerivedLayout<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    viewport_handle: jlong,
    path: JString<'local>,
) -> jboolean {
    let path_str = jstring_to_rust_string(&mut env, path);

    let Some(viewport_state) = VIEWPORT_HANDLES.get(viewport_handle) else {
        return 0;
    };

    match crate::load_pre_derived_layout(viewport_state, path_str) {
        Ok(true) => 1,
        Ok(false) | Err(_) => 0,
    }
}

// =============================================================================
// LayoutCache JNI Implementations
// =============================================================================

/// Not a critical native: `LayoutCache::new` allocates.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheCreate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    LAYOUT_CACHE_HANDLES.insert(std::sync::Arc::new(LayoutCache::new()))
}

/// Not a critical native: dropping the last reference releases the storage
/// provider's `GlobalRef`, and `DeleteGlobalRef` is a JNI call.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    let _ = LAYOUT_CACHE_HANDLES.remove(handle);
}

/// Ingests a delta bundle.
///
/// Plain native: parses a proto of unbounded size and takes the cache's write
/// lock.
///
/// The old body did `Arc::increment_strong_count` followed by `Arc::from_raw`
/// to synthesize an owned `Arc` from a borrowed pointer. `get` returns one
/// directly, with no unbalanced refcount to reason about.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheIngestDeltaBundle<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: jbyteArray,
    handle: jlong,
) {
    let byte_array = unsafe { jni::objects::JByteArray::from_raw(bytes) };
    let vec_bytes = jbytearray_to_vec(&mut env, &byte_array);

    let Some(cache_arc) = LAYOUT_CACHE_HANDLES.get(handle) else {
        log_error!("Aether JNI: ingestDeltaBundle on a destroyed LayoutCache");
        return;
    };

    if let Err(e) = crate::aetherux_client_ingest_delta_bundle(vec_bytes, cache_arc) {
        log_error!("Aether JNI: failed to ingest delta bundle: {:?}", e);
    }
}

/// Loads the app's bundled `NativeAssetSeed` (see
/// `LayoutCache::load_native_seed`). Plain native: parses two protos and
/// reads storage.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheLoadNativeSeed<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    seed: JByteArray<'local>,
) -> jboolean {
    let seed_bytes = if seed.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &seed) };
    let loaded = LAYOUT_CACHE_HANDLES.with(handle, |cache| cache.load_native_seed(seed_bytes));
    jboolean::from(loaded.unwrap_or(false))
}

/// Replaces the process-wide `StyleTable` with `bytes` (see
/// `token_resolver::aether_load_style_table_bytes`). For hosts that link
/// screens themselves, e.g. benchmarks using the dev linker.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheLoadStyleTable<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    if bytes.is_null() {
        return jboolean::from(false);
    }
    let table = jbytearray_to_vec(&mut env, &bytes);
    jboolean::from(crate::token_resolver::aether_load_style_table_bytes(table))
}

/// Begins a session's native asset scope (see
/// `token_resolver::aether_native_assets_begin_session`). Plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeBeginSessionNativeAssets<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jlong {
    crate::token_resolver::aether_native_assets_begin_session() as jlong
}

/// Ends the session's native asset scope and restores the host's (see
/// `token_resolver::aether_native_assets_end_session`). Plain native.
#[no_mangle]
pub unsafe extern "system" fn nativeEndSessionNativeAssets<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jboolean {
    jboolean::from(crate::token_resolver::aether_native_assets_end_session())
}

/// The native asset request headers as alternating name/value entries.
#[no_mangle]
pub unsafe extern "system" fn nativeNativeAssetHeaders<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jobjectArray {
    let mut items: Vec<Option<String>> = Vec::new();
    for (name, value) in crate::token_resolver::aether_native_asset_headers() {
        items.push(Some(name));
        items.push(Some(value));
    }
    optional_strings_to_jarray(&mut env, &items)
}

/// The assets a layout needs fetched before it mounts (see
/// `token_resolver::native_assets_to_fetch`) as `kind, hash, path` triples.
#[no_mangle]
pub unsafe extern "system" fn nativeNativeAssetsToFetch<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    layout: JByteArray<'local>,
) -> jobjectArray {
    let layout_bytes =
        if layout.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &layout) };
    let mut items: Vec<Option<String>> = Vec::new();
    for fetch in crate::token_resolver::aether_native_assets_to_fetch(layout_bytes) {
        items.push(Some(fetch.kind));
        items.push(Some(fetch.hash));
        items.push(Some(fetch.path));
    }
    optional_strings_to_jarray(&mut env, &items)
}

/// Activates a fetched native asset if it embeds `hash`.
#[no_mangle]
pub unsafe extern "system" fn nativeIngestFetchedNativeAsset<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    scope: jlong,
    kind: JString<'local>,
    hash: JString<'local>,
    bytes: JByteArray<'local>,
) -> jboolean {
    let kind = jstring_to_rust_string(&mut env, kind);
    let hash = jstring_to_rust_string(&mut env, hash);
    let bytes = if bytes.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bytes) };
    jboolean::from(crate::token_resolver::aether_ingest_fetched_native_asset_in_scope(
        scope as u64,
        kind,
        hash,
        bytes,
    ))
}

#[no_mangle]
pub unsafe extern "system" fn nativeCacheRegisterAsset<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    asset_id: JString<'local>,
    local_path: JString<'local>,
    hash: JString<'local>,
) {
    let id_str = jstring_to_rust_string(&mut env, asset_id);
    let path_str = jstring_to_rust_string(&mut env, local_path);
    let hash_str = jstring_to_rust_string(&mut env, hash);

    LAYOUT_CACHE_HANDLES.with(handle, |cache| {
        if let Err(e) = cache.register_asset(id_str, path_str, hash_str) {
            log_error!("Aether JNI: failed to register asset: {:?}", e);
        }
    });
}

#[no_mangle]
pub unsafe extern "system" fn nativeCacheCommitRegistryPromotion<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    registry_hash: JString<'local>,
) {
    let hash_str = jstring_to_rust_string(&mut env, registry_hash);

    LAYOUT_CACHE_HANDLES.with(handle, |cache| {
        if let Err(e) = cache.commit_registry_promotion(hash_str) {
            log_error!("Aether JNI: failed to commit registry promotion: {:?}", e);
        }
    });
}

#[no_mangle]
pub unsafe extern "system" fn nativeCacheClearNamespace<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    namespace_id: JString<'local>,
) {
    let ns = jstring_to_rust_string(&mut env, namespace_id);
    if ns.is_empty() || crate::boa_runtime::is_reserved_storage_namespace(&ns) {
        return;
    }
    LAYOUT_CACHE_HANDLES.with(handle, |cache| {
        let _ = cache.db_clear_namespace(ns);
    });
}

/// Installs the Java storage provider and the cache's byte budgets.
///
/// The two budgets arrive as primitive `jlong`s plus presence flags. They used
/// to arrive as boxed `java.lang.Long`s, which meant a `GetMethodID` lookup
/// and a `longValue()` virtual call per argument per call -- reading a field
/// out of a Java object from native code instead of having Java pass the value
/// in. A negative value is treated as absent so a caller cannot ask for a
/// nonsensical budget.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheInitialize<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    provider: jobject,
    max_global_bytes: jlong,
    max_namespace_bytes: jlong,
    has_global_limit: jboolean,
    has_namespace_limit: jboolean,
) {
    let Some(cache) = LAYOUT_CACHE_HANDLES.get(handle) else {
        throw_java(
            &mut env,
            "java/lang/IllegalStateException",
            "initialize on a destroyed LayoutCache",
        );
        return;
    };

    if provider.is_null() {
        throw_java(
            &mut env,
            "java/lang/IllegalArgumentException",
            "Storage provider cannot be null",
        );
        return;
    }

    // The null check above establishes the convention for this function: a bad
    // argument becomes a Java exception, not a process abort. Everything below
    // follows it. A failure here means the provider object does not implement
    // the interface we compiled against, which is precisely the kind of
    // mistake a thrown exception should surface to the caller.
    let provider_obj = unsafe { jni::objects::JObject::from_raw(provider) };
    let parts = (|| {
        let jvm = env.get_java_vm()?;
        let provider_global = env.new_global_ref(&provider_obj)?;
        let class_obj = env.get_object_class(&provider_obj)?;
        let get_method_id = env
            .get_method_id(&class_obj, "getItem", "(Ljava/lang/String;Ljava/lang/String;)[B")?
            .into_raw();
        let set_method_id = env
            .get_method_id(&class_obj, "setItem", "(Ljava/lang/String;Ljava/lang/String;[BI)V")?
            .into_raw();
        let remove_method_id = env
            .get_method_id(&class_obj, "removeItem", "(Ljava/lang/String;Ljava/lang/String;)V")?
            .into_raw();
        let clear_method_id =
            env.get_method_id(&class_obj, "clearNamespace", "(Ljava/lang/String;)V")?.into_raw();
        Ok::<_, jni::errors::Error>((
            jvm,
            provider_global,
            get_method_id,
            set_method_id,
            remove_method_id,
            clear_method_id,
        ))
    })();
    let (jvm, provider_global, get_method_id, set_method_id, remove_method_id, clear_method_id) =
        match parts {
            Ok(parts) => parts,
            Err(e) => {
                // `throw_java` clears any pending exception first: `Throw` is
                // itself a JNI call, and making one with an exception already
                // pending is undefined behavior.
                throw_java(
                    &mut env,
                    "java/lang/IllegalArgumentException",
                    &format!("Storage provider does not implement the expected interface: {e}"),
                );
                return;
            }
        };

    let jni_provider = std::sync::Arc::new(JniStorageProvider {
        jvm,
        provider_global,
        get_method_id,
        set_method_id,
        remove_method_id,
        clear_method_id,
    });

    let global_bytes =
        if has_global_limit != 0 && max_global_bytes >= 0 { Some(max_global_bytes) } else { None };
    let namespace_bytes = if has_namespace_limit != 0 && max_namespace_bytes >= 0 {
        Some(max_namespace_bytes)
    } else {
        None
    };

    if let Err(e) = cache.initialize_internal(jni_provider, global_bytes, namespace_bytes, None) {
        throw_java(
            &mut env,
            "java/lang/RuntimeException",
            &format!("Failed to initialize layout cache: {e:?}"),
        );
    }
}

#[no_mangle]
pub unsafe extern "system" fn nativeCacheResolveAsset<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    asset_id: JString<'local>,
) -> jstring {
    let id_str = jstring_to_rust_string(&mut env, asset_id);
    let resolved = LAYOUT_CACHE_HANDLES.with(handle, |cache| cache.resolve_asset(id_str)).flatten();
    match resolved {
        Some(s) => rust_str_to_jstring(&mut env, &s),
        None => std::ptr::null_mut(),
    }
}

/// `LayoutCache::resolve_route` without the layout bytes: `[route, lfh, "1"|"0", rpc...]`, or
/// null when the cache holds no layout for `path`. The trust in it vouches only for `lfh`, which
/// `nativeCacheLoadLayoutByHash` then reads (fingerprint-checked), so the two calls cannot pair
/// one layout's trust with another layout's bytes.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheResolveRouteMeta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    path: JString<'local>,
) -> jobjectArray {
    let path_str = jstring_to_rust_string(&mut env, path);
    let Some(route) =
        LAYOUT_CACHE_HANDLES.with(handle, |cache| cache.resolve_route(&path_str)).flatten()
    else {
        return std::ptr::null_mut();
    };
    let mut items = vec![
        Some(route.route),
        Some(route.lfh),
        Some(if route.is_trusted { "1" } else { "0" }.to_string()),
    ];
    items.extend(route.allowed_rpcs.into_iter().map(Some));
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_app_policy` as `["1"|"0" dev_host, "1"|"0" per_origin_trust, "1"|"0" allow_loopback_http, allow...]`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheAppPolicy<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jobjectArray {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let policy = crate::aetherux_client_app_policy(bytes);
    let flag = |b: bool| Some(if b { "1" } else { "0" }.to_string());
    let mut items = vec![
        flag(policy.dev_host),
        flag(policy.per_origin_trust),
        flag(policy.allow_loopback_http),
    ];
    items.extend(policy.external_allow.into_iter().map(Some));
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_base_path`: the bundle's normalized `base_path`, empty without one.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheBasePath<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jstring {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let base_path = crate::aetherux_client_base_path(bytes);
    rust_str_to_jstring(&mut env, &base_path)
}

/// `aetherux_client_apply_base_path`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheApplyBasePath<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    route: JString<'local>,
    base_path: JString<'local>,
) -> jstring {
    let route = jstring_to_rust_string(&mut env, route);
    let base_path = jstring_to_rust_string(&mut env, base_path);
    let applied = crate::aetherux_client_apply_base_path(route, base_path);
    rust_str_to_jstring(&mut env, &applied)
}

/// `aetherux_client_route_url`: the URL path of `route`'s `.pb` page under `base_path`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheRouteUrl<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    route: JString<'local>,
    base_path: JString<'local>,
) -> jstring {
    let route = jstring_to_rust_string(&mut env, route);
    let base_path = jstring_to_rust_string(&mut env, base_path);
    let url = crate::aetherux_client_route_url(route, base_path);
    rust_str_to_jstring(&mut env, &url)
}

/// `aetherux_client_layout_base_path`: a `LayoutResponse`'s normalized `base_path`, or "".
#[no_mangle]
pub unsafe extern "system" fn nativeCacheLayoutBasePath<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    layout: JByteArray<'local>,
) -> jstring {
    let bytes = if layout.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &layout) };
    let base_path = crate::aetherux_client_layout_base_path(bytes);
    rust_str_to_jstring(&mut env, &base_path)
}

/// `aetherux_client_external_access`: 0 refuse, 1 untrusted, 2 per-origin.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheExternalAccess<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    dev_host: jboolean,
    per_origin_trust: jboolean,
    external_allow: JObjectArray<'local>,
    url: JString<'local>,
) -> jint {
    let policy = crate::ClientAppPolicy {
        dev_host: dev_host != 0,
        external_allow: jarray_to_strings(&mut env, &external_allow),
        per_origin_trust: per_origin_trust != 0,
        allow_loopback_http: false,
    };
    let url = jstring_to_rust_string(&mut env, url);
    match crate::aetherux_client_external_access(policy, url) {
        crate::ClientExternalAccess::Refuse => 0,
        crate::ClientExternalAccess::Untrusted => 1,
        crate::ClientExternalAccess::PerOrigin => 2,
    }
}

/// `aetherux_client_requires_dev_server`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheRequiresDevServer<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    dev_host: jboolean,
    external_allow: JObjectArray<'local>,
    url: JString<'local>,
) -> jboolean {
    let policy = crate::ClientAppPolicy {
        dev_host: dev_host != 0,
        external_allow: jarray_to_strings(&mut env, &external_allow),
        per_origin_trust: false,
        allow_loopback_http: false,
    };
    let url = jstring_to_rust_string(&mut env, url);
    u8::from(crate::aetherux_client_requires_dev_server(policy, url))
}

/// `aetherux_client_auth_policy` as `["1"|"0" enabled, mode (EndpointAuth number), origin...]`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheAuthPolicy<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jobjectArray {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let policy = crate::aetherux_client_auth_policy(bytes);
    let mode = match policy.mode {
        crate::ClientEndpointAuth::None => 0,
        crate::ClientEndpointAuth::Cookie => 1,
        crate::ClientEndpointAuth::Bearer => 2,
        crate::ClientEndpointAuth::Session => 3,
    };
    let mut items =
        vec![Some(if policy.enabled { "1" } else { "0" }.to_string()), Some(mode.to_string())];
    items.extend(policy.origins.into_iter().map(Some));
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_media_policy` as
/// `["1"|"0" background_audio, "1"|"0" pip, cast_receiver_app_id, route...]`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheMediaPolicy<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jobjectArray {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let policy = crate::aetherux_client_media_policy(bytes);
    let flag = |b: bool| Some(if b { "1" } else { "0" }.to_string());
    let mut items =
        vec![flag(policy.background_audio), flag(policy.pip), Some(policy.cast_receiver_app_id)];
    items.extend(policy.remote_playback.into_iter().map(Some));
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_notifications_policy` as
/// `["1"|"0" enabled, register_endpoint, unregister_endpoint, foreground, android_transport,
///   web_vapid_public_key, channel_count, (id, name, importance, description)*, app_routes...]`.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheNotificationsPolicy<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jobjectArray {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let policy = crate::aetherux_client_notifications_policy(bytes);
    let mut items = vec![
        Some(if policy.enabled { "1" } else { "0" }.to_string()),
        Some(policy.register_endpoint),
        Some(policy.unregister_endpoint),
        Some(policy.foreground),
        Some(policy.android_transport),
        Some(policy.web_vapid_public_key),
        Some(policy.android_channels.len().to_string()),
    ];
    for ch in policy.android_channels {
        items.push(Some(ch.id));
        items.push(Some(ch.name));
        items.push(Some(ch.importance));
        items.push(Some(ch.description));
    }
    items.extend(policy.app_routes.into_iter().map(Some));
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_offline_queue`: the `offline.queue` path patterns (STATE_SEMANTICS.md §6a).
#[no_mangle]
pub unsafe extern "system" fn nativeCacheOfflineQueue<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    bundle: JByteArray<'local>,
) -> jobjectArray {
    let bytes = if bundle.is_null() { Vec::new() } else { jbytearray_to_vec(&mut env, &bundle) };
    let items: Vec<Option<String>> =
        crate::aetherux_client_offline_queue(bytes).into_iter().map(Some).collect();
    optional_strings_to_jarray(&mut env, &items)
}

/// `aetherux_client_auth_attachment`: the credential kind a request carries as its
/// `EndpointAuth` number (0 none, 1 cookie, 2 bearer, 3 session). `kind` is 0 server action,
/// 1 route, 2 layout, 3 lazy view, 4 resource, 5 media, 6 script fetch, 7 notifications.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn nativeCacheAuthAttachment<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    enabled: jboolean,
    mode: jint,
    origins: JObjectArray<'local>,
    kind: jint,
    url: JString<'local>,
    app_origin: JString<'local>,
    endpoint_auth: jint,
    trusted: jboolean,
) -> jint {
    use crate::{ClientAuthRequestKind as K, ClientEndpointAuth as A};
    let policy = crate::ClientAuthPolicy {
        enabled: enabled != 0,
        mode: A::from_proto_number(mode),
        origins: jarray_to_strings(&mut env, &origins),
    };
    let kind = match kind {
        0 => K::ServerAction,
        1 => K::Route,
        2 => K::Layout,
        3 => K::LazyView,
        4 => K::Resource,
        5 => K::Media,
        7 => K::Notifications,
        _ => K::ScriptFetch,
    };
    let url = jstring_to_rust_string(&mut env, url);
    let app_origin = jstring_to_rust_string(&mut env, app_origin);
    match crate::aetherux_client_auth_attachment(
        policy,
        kind,
        url,
        app_origin,
        endpoint_auth,
        trusted != 0,
    ) {
        A::None => 0,
        A::Cookie => 1,
        A::Bearer => 2,
        A::Session => 3,
    }
}

/// `LayoutCache::load_layout_by_hash`, or null on a miss or a fingerprint mismatch.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheLoadLayoutByHash<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    lfh: JString<'local>,
) -> jbyteArray {
    let lfh_str = jstring_to_rust_string(&mut env, lfh);
    match LAYOUT_CACHE_HANDLES.with(handle, |cache| cache.load_layout_by_hash(lfh_str)).flatten() {
        Some(bytes) => bytes_to_jbytearray(&mut env, &bytes),
        None => std::ptr::null_mut(),
    }
}

/// `aetherux_client_complete_layout_response`, or null when the response omits a layout this
/// client does not hold.
#[no_mangle]
pub unsafe extern "system" fn nativeCacheCompleteLayoutResponse<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    response: JByteArray<'local>,
) -> jbyteArray {
    let bytes = jbytearray_to_vec(&mut env, &response);
    let Some(cache) = LAYOUT_CACHE_HANDLES.get(handle) else {
        return bytes_to_jbytearray(&mut env, &bytes);
    };
    match crate::aetherux_client_complete_layout_response(bytes, cache) {
        Some(out) => bytes_to_jbytearray(&mut env, &out),
        None => std::ptr::null_mut(),
    }
}
