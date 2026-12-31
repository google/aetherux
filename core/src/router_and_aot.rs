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

use super::*;

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct RouteParam {
    pub key: String,
    pub value: String,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct NavigationFrame {
    pub path: String,
    pub params: Vec<RouteParam>,
    pub state_scope_id: String,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub enum ShellNavigationCommand {
    /// `transition` is a `ScreenTransition` enum number, not a free integer.
    /// It is held as an `i32` rather than as the generated proto enum so this
    /// type stays a plain data enum the uniffi bindings can cross; the proto
    /// remains the single definition of what the numbers mean, and both ends
    /// convert at the boundary. `0` is UNSPECIFIED: let the platform choose.
    PushScreen {
        path: String,
        layout_bytes: Vec<u8>,
        transition: i32,
    },
    PopScreen {
        path: String,
    },
    /// See `PushScreen::transition`.
    ReplaceScreen {
        path: String,
        layout_bytes: Vec<u8>,
        transition: i32,
    },
    ReloadScreen {
        path: String,
    },
    RefreshViewport,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
pub struct Router {
    route_templates: Mutex<HashMap<String, Vec<u8>>>, // path -> layout Flatbuffer
    back_stack: Mutex<Vec<NavigationFrame>>,
    forward_stack: Mutex<Vec<NavigationFrame>>,
    command_queue: Mutex<Vec<ShellNavigationCommand>>,
}

impl Default for Router {
    fn default() -> Self {
        Self::new()
    }
}

fn alternate_index_route(path: &str) -> Option<&'static str> {
    match path {
        "/" => Some("/index"),
        "/index" => Some("/"),
        _ => None,
    }
}

fn get_route_template<'a>(
    templates: &'a HashMap<String, Vec<u8>>,
    path: &str,
) -> Option<&'a Vec<u8>> {
    templates.get(path).or_else(|| alternate_index_route(path).and_then(|alt| templates.get(alt)))
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl Router {
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi::constructor
    )]
    pub fn new() -> Self {
        Self {
            route_templates: Mutex::new(HashMap::new()),
            back_stack: Mutex::new(Vec::new()),
            forward_stack: Mutex::new(Vec::new()),
            command_queue: Mutex::new(Vec::new()),
        }
    }

    pub fn register_route(&self, path: String, layout_bytes: Vec<u8>) {
        self.route_templates.lock_recover().insert(path, layout_bytes);
    }

    /// Whether `path` has a layout template (`register_route` / `push_layout`), so `push` can
    /// navigate to it without the shell resolving the route first.
    pub fn has_route(&self, path: String) -> bool {
        let templates = self.route_templates.lock_recover();
        get_route_template(&templates, &path).is_some()
    }

    /// Records `path` as the root of an empty back stack, without queuing a command: the shell
    /// already shows it (the host applied its layout directly). `pop` from the first pushed screen
    /// then returns to it. A no-op once the stack has a frame.
    pub fn seed_root(&self, path: String) {
        let mut stack = self.back_stack.lock_recover();
        if stack.is_empty() {
            let state_scope_id = format!("screen_{}", path.replace('/', "_"));
            stack.push(NavigationFrame { path, params: Vec::new(), state_scope_id });
        }
    }

    /// `push` to `path` with the layout the shell resolved for it (its local copy or the app
    /// server's), kept as the route's template for `forward`.
    pub fn push_layout(
        &self,
        path: String,
        layout_bytes: Vec<u8>,
        params: Vec<RouteParam>,
        transition: i32,
    ) -> Result<(), AetherError> {
        self.register_route(path.clone(), layout_bytes);
        self.push(path, params, transition)
    }

    /// The `replace` counterpart of `push_layout`.
    pub fn replace_layout(
        &self,
        path: String,
        layout_bytes: Vec<u8>,
        params: Vec<RouteParam>,
        transition: i32,
    ) -> Result<(), AetherError> {
        self.register_route(path.clone(), layout_bytes);
        self.replace(path, params, transition)
    }

    pub fn bootstrap_navigation(&self, initial_route: String) -> Result<(), AetherError> {
        let templates = self.route_templates.lock_recover();
        if let Some(layout) = get_route_template(&templates, &initial_route) {
            let mut stack = self.back_stack.lock_recover();
            stack.clear();
            self.forward_stack.lock_recover().clear();
            stack.push(NavigationFrame {
                path: initial_route.clone(),
                params: Vec::new(),
                state_scope_id: format!("screen_{}", initial_route.replace('/', "_")),
            });

            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::ReplaceScreen {
                path: initial_route,
                layout_bytes: layout.clone(),
                // Bootstrapping is not a navigation anybody asked to animate.
                transition: 0,
            });
            Ok(())
        } else {
            Err(AetherError::ScriptError {
                details: format!("Initial route not found: {}", initial_route),
            })
        }
    }

    /// `transition` is a `ScreenTransition` enum number; pass `0`
    /// (UNSPECIFIED) to let the shell pick an animation from the navigation
    /// direction. The router does not interpret it, only forwards it.
    pub fn push(
        &self,
        path: String,
        params: Vec<RouteParam>,
        transition: i32,
    ) -> Result<(), AetherError> {
        let templates = self.route_templates.lock_recover();
        if let Some(layout) = get_route_template(&templates, &path) {
            let mut stack = self.back_stack.lock_recover();
            self.forward_stack.lock_recover().clear();
            let frame_id = format!("screen_{}_{}", path.replace('/', "_"), stack.len());
            stack.push(NavigationFrame { path: path.clone(), params, state_scope_id: frame_id });

            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::PushScreen {
                path,
                layout_bytes: layout.clone(),
                transition,
            });
            Ok(())
        } else {
            Err(AetherError::ScriptError { details: format!("Route path not found: {}", path) })
        }
    }

    /// Swaps the top of the back stack instead of growing it, so the screen
    /// being left cannot be returned to. The counterpart to `push` for
    /// `navigate(url, { replace: true })`.
    ///
    /// Replacing an empty stack is a push: there is nothing to swap, and
    /// erroring here would make the first navigation of a session fail purely
    /// because it asked not to be remembered.
    ///
    /// See `push` for the meaning of `transition`.
    pub fn replace(
        &self,
        path: String,
        params: Vec<RouteParam>,
        transition: i32,
    ) -> Result<(), AetherError> {
        let templates = self.route_templates.lock_recover();
        if let Some(layout) = get_route_template(&templates, &path) {
            let mut stack = self.back_stack.lock_recover();
            stack.pop();
            let frame_id = format!("screen_{}_{}", path.replace('/', "_"), stack.len());
            stack.push(NavigationFrame { path: path.clone(), params, state_scope_id: frame_id });

            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::ReplaceScreen {
                path,
                layout_bytes: layout.clone(),
                transition,
            });
            Ok(())
        } else {
            Err(AetherError::ScriptError { details: format!("Route path not found: {}", path) })
        }
    }

    pub fn pop(&self) -> Result<(), AetherError> {
        let mut stack = self.back_stack.lock_recover();
        if stack.len() > 1 {
            if let Some(popped) = stack.pop() {
                self.forward_stack.lock_recover().push(popped);
            }
            let Some(target_frame) = stack.last() else {
                return Err(AetherError::ScriptError {
                    details: "Back stack unexpectedly empty after pop".to_string(),
                });
            };

            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::PopScreen { path: target_frame.path.clone() });
            Ok(())
        } else {
            Err(AetherError::ScriptError {
                details: "Cannot pop the root screen of the app".to_string(),
            })
        }
    }

    pub fn forward(&self) -> Result<(), AetherError> {
        let mut fwd = self.forward_stack.lock_recover();
        if let Some(frame) = fwd.pop() {
            let templates = self.route_templates.lock_recover();
            let layout = get_route_template(&templates, &frame.path).cloned().unwrap_or_default();
            let path = frame.path.clone();
            self.back_stack.lock_recover().push(frame);
            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::PushScreen {
                path,
                layout_bytes: layout,
                transition: 0,
            });
            Ok(())
        } else {
            Err(AetherError::ScriptError {
                details: "Cannot go forward: forward stack is empty".to_string(),
            })
        }
    }

    pub fn poll_navigation_commands(&self) -> Vec<ShellNavigationCommand> {
        let mut queue = self.command_queue.lock_recover();
        std::mem::take(&mut *queue)
    }

    pub fn reload(&self) -> Result<(), AetherError> {
        let stack = self.back_stack.lock_recover();
        if let Some(current_frame) = stack.last() {
            let mut queue = self.command_queue.lock_recover();
            queue.push(ShellNavigationCommand::ReloadScreen { path: current_frame.path.clone() });
            Ok(())
        } else {
            Err(AetherError::ScriptError {
                details: "Cannot reload: backstack is empty".to_string(),
            })
        }
    }
}

/// The media queries of the screen that is currently mounted, each paired with
/// the comparison to evaluate when the environment changes.
///
/// `useMedia` reaches the client as a derived state key rather than an inlined
/// comparison, because the web answers a query with `matchMedia` and mobile
/// cannot. Mobile therefore has to answer it here, and it has to answer it
/// again on every rotation and resize -- which happens in `update_environment`,
/// long after the layout that declared the queries has been parsed and dropped.
///
/// Global for the same reason `GLOBAL_TOKEN_RESOLVER` and
/// `GLOBAL_STYLE_TABLE` are: the layout applicator is handed a
/// `AetherHostState` and a `StateStore`, never an `AotEngine`, so there is no
/// object both the parse and the environment update can see. One screen is
/// mounted at a time, so one slot is enough, and each parse replaces it.
///
/// A `StateChangeListener` would be the tidier seam. Notification now runs
/// on a snapshot with the listener lock released, so re-entrant publishes no
/// longer deadlock; the static stays because the parse still has no handle
/// on the engine that would own such a listener.
static MOUNTED_MEDIA_QUERIES: std::sync::OnceLock<std::sync::RwLock<Vec<(String, ProtoExpr)>>> =
    std::sync::OnceLock::new();

fn mounted_media_queries() -> &'static std::sync::RwLock<Vec<(String, ProtoExpr)>> {
    MOUNTED_MEDIA_QUERIES.get_or_init(|| std::sync::RwLock::new(Vec::new()))
}

/// Replaces the stashed media queries with the ones the newly mounted screen
/// declares. Called once per layout, before the first evaluation.
pub fn set_mounted_media_queries(queries: Vec<(String, ProtoExpr)>) {
    if let Ok(mut slot) = mounted_media_queries().write() {
        *slot = queries;
    }
}

/// Evaluates every stashed media query against the current environment and
/// writes the answer to its state key.
///
/// The value is always written, never left unset: a binding reading a key with
/// no value would render as though the query were unanswered rather than
/// unmatched, and "unmatched" is the meaning CSS gives a query whose feature the
/// device does not have. Anything that fails to evaluate -- a clause mobile
/// cannot lower, a viewport not yet reported -- is therefore `false`, which is
/// also what the compiler lowered those clauses to.
pub fn publish_media_query_state(state_store: &std::sync::Arc<StateStore>) {
    let Ok(queries) = mounted_media_queries().read() else {
        return;
    };
    if queries.is_empty() {
        return;
    }
    let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
    for (key, fallback) in queries.iter() {
        let matched =
            evaluator.evaluate_view(fallback.as_view()).map(|v| v.is_truthy()).unwrap_or(false);
        state_store.set_state(key.clone(), matched.to_string());
    }
}

// Highly secure, sub-millisecond Rust AOT layout evaluation engine!
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
pub struct AotEngine {
    state_store: std::sync::Arc<StateStore>,
    router: std::sync::Arc<Router>,
    layout_cache: Option<std::sync::Arc<LayoutCache>>,
    /// Plugin calls produced by script entry points that do not return a
    /// `ScriptExecutionResponse` of their own (state derivation, callback
    /// resolution). They ride along with the next response that is built, or
    /// can be drained explicitly with the `*_and_flush` variants.
    pending_plugin_calls: std::sync::Mutex<Vec<layout_proto::PluginCall>>,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AotEngine {
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi::constructor
    )]
    pub fn new(
        state_store: std::sync::Arc<StateStore>,
        layout_cache: Option<std::sync::Arc<LayoutCache>>,
    ) -> Self {
        Self {
            state_store,
            router: std::sync::Arc::new(Router::new()),
            layout_cache,
            pending_plugin_calls: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Registers a host [`AetherLocaleFormatter`] on this engine's [`StateStore`].
    pub fn set_locale_formatter(&self, formatter: Box<dyn AetherLocaleFormatter>) {
        self.state_store.set_locale_formatter(formatter);
    }

    /// Bumps the locale generation counter on this engine's [`StateStore`] and refreshes
    /// `sys.deviceLocale` from the registered host formatter.
    pub fn bump_locale_generation(&self) -> u64 {
        self.state_store.bump_locale_generation()
    }

    pub fn update_environment(
        &self,
        color_scheme: String,
        font_scale: f64,
        viewport_width: f64,
        viewport_height: f64,
        platform: String,
    ) {
        let font_scale_str = if font_scale.fract() == 0.0 {
            format!("{:.1}", font_scale)
        } else {
            font_scale.to_string()
        };
        // Shared styles materialized from here on resolve themed colors for this scheme;
        // mounted trees follow on `AetherHostState::apply_color_scheme`.
        crate::token_resolver::set_color_scheme_dark(color_scheme.eq_ignore_ascii_case("dark"));
        self.state_store.set_state("sys.colorScheme".to_string(), color_scheme);
        self.state_store.set_state("sys.fontScale".to_string(), font_scale_str);
        if viewport_width > 0.0 {
            self.state_store.set_state("sys.viewportWidth".to_string(), viewport_width.to_string());
        }
        if viewport_height > 0.0 {
            self.state_store
                .set_state("sys.viewportHeight".to_string(), viewport_height.to_string());
        }
        self.state_store
            .set_state("sys.platform".to_string(), platform.trim().to_ascii_lowercase());

        // The viewport keys just moved, so every media query derived from them
        // has to be re-answered. Last, so the evaluation reads the environment
        // that was just written rather than the previous one.
        publish_media_query_state(&self.state_store);
    }

    pub fn run_state_derivation(&self, viewport_state: std::sync::Arc<AetherHostState>) {
        self.run_state_derivation_internal(&viewport_state, None);
    }

    /// Runs the viewport's state-derivation module inside `namespace_id` when the route is
    /// untrusted so distinct untrusted routes do not collapse into `"default_static"`.
    pub fn run_state_derivation_in_namespace(
        &self,
        viewport_state: std::sync::Arc<AetherHostState>,
        namespace_id: String,
    ) {
        self.run_state_derivation_internal(&viewport_state, Some(&namespace_id));
    }

    /// Runs the viewport's state-derivation module and returns a serialized
    /// `ScriptExecutionResponse` carrying every plugin call queued so far
    /// (including calls left over from earlier `resolve_plugin_callback`
    /// invocations). Hosts that dispatch plugin calls should prefer this over
    /// `run_state_derivation`, which would otherwise hold them until the next
    /// `evaluate_script*` response.
    pub fn run_state_derivation_and_flush(
        &self,
        viewport_state: std::sync::Arc<AetherHostState>,
    ) -> Vec<u8> {
        self.flush_derivation_response(&viewport_state, None)
    }

    /// Like `run_state_derivation_and_flush`, binding untrusted routes to `namespace_id`.
    pub fn run_state_derivation_and_flush_in_namespace(
        &self,
        viewport_state: std::sync::Arc<AetherHostState>,
        namespace_id: String,
    ) -> Vec<u8> {
        self.flush_derivation_response(&viewport_state, Some(&namespace_id))
    }

    /// Drains the plugin calls that accumulated outside of a scripted response.
    pub fn take_pending_plugin_calls(&self) -> Vec<u8> {
        let mut resp = ScriptExecutionResponse::new();
        resp.plugin_calls_mut().extend(self.drain_pending_plugin_calls());
        resp.serialize().unwrap_or_default()
    }

    pub fn get_router(&self) -> std::sync::Arc<Router> {
        self.router.clone()
    }

    pub fn refresh_viewport(&self) {
        let mut queue = self.router.command_queue.lock_recover();
        queue.push(ShellNavigationCommand::RefreshViewport);
    }

    pub fn get_raw_pointer(&self) -> u64 {
        self as *const Self as u64
    }

    /// Evaluates a script as a fully trusted, host-owned surface.
    ///
    /// Prefer `evaluate_script_sandboxed` from the renderer so that route trust and the
    /// RPC allowlist reach the engine; this entry point exists for host code that is
    /// itself the trust root (bootstrap, tests, system namespaces).
    pub fn evaluate_script(&self, script: String, namespace_id: String) -> Vec<u8> {
        self.evaluate_script_with_trust(script, namespace_id, true, Vec::new(), String::new())
    }

    /// Evaluates a script with an explicit trust level and RPC allowlist.
    ///
    /// `is_trusted == false` confines state writes to the `sandbox.` prefix, filters plugin
    /// invocations through `allowed_rpc`, and binds the storage namespace to `namespace_id`
    /// regardless of what the script passes.
    pub fn evaluate_script_sandboxed(
        &self,
        script: String,
        namespace_id: String,
        is_trusted: bool,
        allowed_rpc: Vec<String>,
    ) -> Vec<u8> {
        self.evaluate_script_with_trust(
            script,
            namespace_id,
            is_trusted,
            allowed_rpc,
            String::new(),
        )
    }

    /// `evaluate_script_sandboxed` with the dispatching action's row variables
    /// in scope. `row_scope` is a serialized `Action.row_scope` (a
    /// `LiteralStruct`, carrying `$event` when the client merged it in): each
    /// variable is a `const` inside the script's wrapper, so a handler in a
    /// list row (`select(thread.id)`) reads its row's `thread`. Empty bytes
    /// bind nothing.
    pub fn evaluate_script_sandboxed_in_row_scope(
        &self,
        script: String,
        namespace_id: String,
        is_trusted: bool,
        allowed_rpc: Vec<String>,
        row_scope: Vec<u8>,
    ) -> Vec<u8> {
        let prelude = row_scope_prelude(&row_scope);
        self.evaluate_script_with_trust(script, namespace_id, is_trusted, allowed_rpc, prelude)
    }

    /// Evaluates a screen's `script_module` or JS bundle at top level (`wrap = false`)
    /// so top-level `function` declarations register on the realm global object,
    /// returning a serialized `ScriptExecutionResponse` with any queued plugin calls.
    pub fn evaluate_script_module(
        &self,
        script: String,
        namespace_id: String,
        is_trusted: bool,
    ) -> Vec<u8> {
        #[cfg(feature = "boa_scripting")]
        {
            let effective_trusted = is_trusted && self.state_store.is_route_trusted();
            let (realm, realm_trusted) =
                if let Some(guest_realm) = self.state_store.mcp_app_guest_realm() {
                    guest_realm
                } else if effective_trusted {
                    ("system".to_string(), true)
                } else if !namespace_id.is_empty() {
                    (namespace_id, false)
                } else {
                    let route = self
                        .state_store
                        .get_state("sys.active_route".to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "default_static".to_string());
                    (route, false)
                };
            let res = self.evaluate_module_once(
                &script,
                |text| {
                    BoaRuntime::execute_module(
                        text,
                        self.state_store.clone(),
                        self.layout_cache.clone(),
                        realm.clone(),
                        realm_trusted,
                    )
                },
                String::as_str,
            );
            let script_res = match res {
                Ok(val) => val,
                Err(e) => format!("Boa Exception: {}", e),
            };
            let flushed = BoaRuntime::flush_plugin_queue();
            let mut resp = ScriptExecutionResponse::new();
            resp.set_result(script_res);
            resp.plugin_calls_mut().extend(self.drain_pending_plugin_calls());
            resp.plugin_calls_mut().extend(flushed);
            resp.serialize().unwrap_or_default()
        }
        #[cfg(not(feature = "boa_scripting"))]
        {
            let _ = (script, namespace_id, is_trusted);
            let mut resp = ScriptExecutionResponse::new();
            resp.set_result("Unsupported syntax (scripting is disabled)".to_string());
            resp.serialize().unwrap_or_default()
        }
    }

    fn evaluate_script_with_trust(
        &self,
        script: String,
        namespace_id: String,
        is_trusted: bool,
        allowed_rpc: Vec<String>,
        prelude: String,
    ) -> Vec<u8> {
        #[cfg(feature = "boa_scripting")]
        {
            let (namespace_id, is_trusted, allowed_rpc) =
                match self.state_store.mcp_app_guest_realm() {
                    Some((guest_ns, guest_trusted)) => {
                        let rpc = if guest_trusted { allowed_rpc } else { Vec::new() };
                        (guest_ns, guest_trusted, rpc)
                    }
                    None => {
                        let route_trusted = self.state_store.is_route_trusted();
                        let effective_trusted = is_trusted && route_trusted;
                        let rpc =
                            if is_trusted && !route_trusted { Vec::new() } else { allowed_rpc };
                        let ns = if !effective_trusted && namespace_id.is_empty() {
                            self.state_store
                                .get_state("sys.active_route".to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "default_static".to_string())
                        } else {
                            namespace_id
                        };
                        (ns, effective_trusted, rpc)
                    }
                };
            // Run the script; the plugin calls it queued come back with the
            // result rather than through a thread-local.
            let (script_res, plugin_calls) =
                match BoaRuntime::execute_sandboxed_collect_with_prelude(
                    &script,
                    &prelude,
                    self.state_store.clone(),
                    self.layout_cache.clone(),
                    namespace_id.clone(),
                    is_trusted,
                    &allowed_rpc,
                ) {
                    Ok((res, calls)) => (res, calls),
                    Err(e) => (format!("Boa Exception: {}", e), Vec::new()),
                };

            let mut resp = ScriptExecutionResponse::new();
            resp.set_result(script_res);
            resp.plugin_calls_mut().extend(self.drain_pending_plugin_calls());
            resp.plugin_calls_mut().extend(plugin_calls);
            resp.serialize().unwrap_or_default()
        }
        #[cfg(not(feature = "boa_scripting"))]
        {
            let _ = (script, namespace_id, is_trusted, allowed_rpc, prelude);
            let mut resp = ScriptExecutionResponse::new();
            resp.set_result("Unsupported syntax (scripting is disabled)".to_string());
            resp.serialize().unwrap_or_default()
        }
    }

    /// Evaluates a binary-encoded Protobuf CEL Expr AST against the native AstEvaluator.
    ///
    /// `row_scope` is a serialized `LiteralStruct` of variables visible to the
    /// expression -- an action's `Action.row_scope` -- or empty for none. This
    /// is the UniFFI (Swift) entry point; the JNI bridge uses the typed
    /// [`AotEngine::evaluate_ast_with_locals`] and
    /// [`AotEngine::evaluate_ast_in_row_scope`].
    pub fn evaluate_ast(&self, ast_bytes: Vec<u8>, row_scope: Vec<u8>) -> String {
        self.evaluate_ast_in_row_scope(&ast_bytes, &row_scope)
    }

    /// Evaluates a state-valued expression -- `SetStateParams.value_expr`,
    /// `ServerActionParams.optimistic_state` -- and returns what it writes,
    /// formatted for the store (see [`EvaluatedStateWrites`]). `row_scope` is
    /// as for `evaluate_ast`. The UniFFI (Swift) entry point.
    pub fn evaluate_state_writes(
        &self,
        ast_bytes: Vec<u8>,
        row_scope: Vec<u8>,
    ) -> EvaluatedStateWrites {
        self.evaluate_state_writes_in_scope(&ast_bytes, row_scope_locals(&row_scope))
    }

    /// Resolves an `Action.commands_ref` AST against the screen's command
    /// table and returns the commands to run, in the cursor layout of
    /// `cursor_codec::write_command_list` (Swift reads it with
    /// `UpbBinaryCursor.list`). `row_scope` is the action's serialized
    /// `Action.row_scope`, as for `evaluate_ast`. See
    /// `StateStore::command_list_cursor_for`.
    pub fn resolve_commands_ref(&self, ast_bytes: Vec<u8>, row_scope: Vec<u8>) -> Vec<u8> {
        self.resolve_commands_ref_in_scope(&ast_bytes, row_scope_locals(&row_scope))
    }

    /// `row_scope` with one more variable: `name` bound to `ast_bytes` evaluated in `row_scope`
    /// (a `LET` binding, STATE_SEMANTICS.md §18.1). The UniFFI (Swift) entry point.
    pub fn row_scope_with(&self, row_scope: Vec<u8>, name: String, ast_bytes: Vec<u8>) -> Vec<u8> {
        self.row_scope_with_binding(&row_scope, &name, &ast_bytes)
    }

    /// One row scope per element of `list_ast` evaluated in `row_scope`, each `row_scope` with
    /// `item_binding` (and `index_binding`, when not empty) bound (a `FOR_EACH`, STATE_SEMANTICS.md
    /// §18.1). The UniFFI (Swift) entry point.
    pub fn for_each_row_scopes(
        &self,
        row_scope: Vec<u8>,
        list_ast: Vec<u8>,
        item_binding: String,
        index_binding: String,
    ) -> Vec<Vec<u8>> {
        self.row_scopes_for_each(&row_scope, &list_ast, &item_binding, &index_binding)
    }
}

/// Most elements one `FOR_EACH` runs (STATE_SEMANTICS.md §18.1).
pub const MAX_LOOP_ITERATIONS: usize = 256;

/// A serialized `LiteralStruct` of `fields`: appended to a serialized row scope, it adds (or
/// replaces) those variables, since a later field of a protobuf map wins.
fn row_scope_entry(fields: &[(&str, &ast_evaluator::EvaluatedValue)]) -> Vec<u8> {
    let mut scope = layout_proto::LiteralStruct::new();
    for (name, value) in fields {
        scope.fields_mut().insert(*name, crate::entity_arena::evaluated_to_literal_value(value));
    }
    protobuf::Serialize::serialize(&scope).map(|b| b.to_vec()).unwrap_or_default()
}

impl AotEngine {
    /// See [`AotEngine::row_scope_with`]. A binding that fails to evaluate is `null`.
    pub fn row_scope_with_binding(
        &self,
        row_scope: &[u8],
        name: &str,
        ast_bytes: &[u8],
    ) -> Vec<u8> {
        let value = self
            .evaluate_value_in_scope(ast_bytes, row_scope_locals(row_scope))
            .unwrap_or(ast_evaluator::EvaluatedValue::Null);
        let mut out = row_scope.to_vec();
        out.extend(row_scope_entry(&[(name, &value)]));
        out
    }

    /// See [`AotEngine::for_each_row_scopes`]. A value that is not a list runs nothing; at most
    /// [`MAX_LOOP_ITERATIONS`] elements run.
    pub fn row_scopes_for_each(
        &self,
        row_scope: &[u8],
        list_ast: &[u8],
        item_binding: &str,
        index_binding: &str,
    ) -> Vec<Vec<u8>> {
        let Some(ast_evaluator::EvaluatedValue::Array(items)) =
            self.evaluate_value_in_scope(list_ast, row_scope_locals(row_scope))
        else {
            return Vec::new();
        };
        items
            .iter()
            .take(MAX_LOOP_ITERATIONS)
            .enumerate()
            .map(|(i, item)| {
                let index = ast_evaluator::EvaluatedValue::Number(i as f64);
                let mut fields = vec![(item_binding, item)];
                if !index_binding.is_empty() {
                    fields.push((index_binding, &index));
                }
                let mut out = row_scope.to_vec();
                out.extend(row_scope_entry(&fields));
                out
            })
            .collect()
    }
}

/// Whole-string glob match for cache invalidation: `*` matches any run of
/// characters (including none) and every other character matches only itself,
/// so a server-supplied pattern can never act as a regular expression.
pub(crate) fn invalidation_glob_matches(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let [first, middle @ .., last] = parts.as_slice() else {
        return pattern == text;
    };
    if text.len() < first.len() + last.len() || !text.starts_with(first) || !text.ends_with(last) {
        return false;
    }
    // Leftmost matching of each literal run is enough when `*` is the only wildcard.
    let mut rest = &text[first.len()..text.len() - last.len()];
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

/// Flattens an evaluated `Action.commands_ref` into command-table keys, in
/// order: a string is a key (empty is skipped), a list contributes its
/// elements recursively, and anything else contributes nothing.
pub(crate) fn collect_command_keys(value: &ast_evaluator::EvaluatedValue, keys: &mut Vec<String>) {
    match value {
        ast_evaluator::EvaluatedValue::String(s) if !s.is_empty() => keys.push(s.clone()),
        ast_evaluator::EvaluatedValue::Array(items) => {
            for item in items {
                collect_command_keys(item, keys);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn escape_js_string(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len() + 2);
    escaped.push('"');
    for c in s.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(c),
        }
    }
    escaped.push('"');
    escaped
}

/// JavaScript `const` declarations for the variables of a serialized
/// `Action.row_scope`, run before an action's script (see
/// [`AotEngine::evaluate_script_sandboxed_in_row_scope`]). Each value is
/// parsed from JSON (`JSON.parse`), so the script sees exactly the row's
/// data. A name that isn't a plain ASCII JavaScript identifier, is a reserved
/// word, or would shadow the wrapper's own bindings (`event`, `Aether`,
/// `__ae_*`) is skipped. A row variable may shadow a global such as `String`
/// or `state`, as a prop of the same name does on the web.
pub fn row_scope_prelude(row_scope: &[u8]) -> String {
    #[rustfmt::skip]
    const RESERVED: &[&str] = &[
        "event", "Aether", "globalThis", "arguments", "eval", "await", "break", "case", "catch",
        "class", "const", "continue", "debugger", "default", "delete", "do", "else", "enum", "export",
        "extends", "false", "finally", "for", "function", "if", "implements", "import", "in",
        "instanceof", "interface", "let", "new", "null", "package", "private", "protected",
        "public", "return", "static", "super", "switch", "this", "throw", "true", "try",
        "typeof", "undefined", "var", "void", "while", "with", "yield",
    ];
    fn is_identifier(name: &str) -> bool {
        let mut chars = name.chars();
        matches!(chars.next(), Some(c) if c == '_' || c == '$' || c.is_ascii_alphabetic())
            && chars.all(|c| c == '_' || c == '$' || c.is_ascii_alphanumeric())
    }
    let mut out = String::new();
    let mut has_event = false;
    for (name, value) in row_scope_locals(row_scope) {
        if !is_identifier(&name) || RESERVED.contains(&name.as_str()) || name.starts_with("__ae_") {
            aether_debug!("row_scope: {name:?} is not bound for scripts");
            continue;
        }
        let json = value.to_json_value().to_string();
        out.push_str(&format!(
            "  const {name} = JSON.parse({});\n",
            serde_json::Value::String(json)
        ));
        has_event |= name == "$event";
    }
    if has_event {
        // The wrapper's `event` (what `(e) => ...` handlers read) carries the payload too, with
        // `value` / `checked` on `target` and `currentTarget` as on the web.
        out.push_str(EVENT_FROM_PAYLOAD);
    }
    out
}

/// Puts `$event` where handlers read it: onto the wrapper's DOM-shaped `event`
/// stub (fields copied, `value` / `checked` also on `target` and
/// `currentTarget`, the stub's own `target`, `currentTarget` and no-op methods
/// kept) and on `Aether.$event`, which value callbacks read
/// (`(text) => ...` lowers to `Aether?.$event?.value`). The realm's `Aether` is
/// frozen, so the script sees a wrapper-local `Aether` whose prototype is the
/// real one: the payload exists only for that script. Uses no globals besides
/// `globalThis`, so a row variable named `Object` doesn't break it.
const EVENT_FROM_PAYLOAD: &str = "  const Aether = { __proto__: globalThis.Aether, $event: $event };
  if ($event && typeof $event === 'object') {
    for (const k in $event) {
      if (k !== 'target' && k !== 'currentTarget' && k !== 'preventDefault' && k !== 'stopPropagation') {
        event[k] = $event[k];
      }
    }
    for (const t of [event.target, event.currentTarget]) {
      if (t && typeof t === 'object') {
        if ('value' in $event) t.value = $event.value;
        if ('checked' in $event) t.checked = $event.checked;
      }
    }
  }
";

/// The variables of a serialized `Action.row_scope` (a `LiteralStruct`), as
/// evaluator locals. Empty or unparseable bytes bind nothing.
pub fn row_scope_locals(row_scope: &[u8]) -> Vec<(String, ast_evaluator::EvaluatedValue)> {
    if row_scope.is_empty() {
        return Vec::new();
    }
    let Ok(scope) = <layout_proto::LiteralStruct as ProtoParse>::parse(row_scope) else {
        aether_warn!("row_scope: not a LiteralStruct; evaluating without it");
        return Vec::new();
    };
    scope
        .fields()
        .into_iter()
        .filter_map(|(name, value)| {
            let name = name.to_str().ok()?.to_string();
            Some((name, entity_arena::literal_value_to_evaluated(&value)))
        })
        .collect()
}

impl AotEngine {
    /// Evaluates `ast_bytes` with the variables of a serialized
    /// `Action.row_scope` in scope (see [`row_scope_locals`]).
    pub fn evaluate_ast_in_row_scope(&self, ast_bytes: &[u8], row_scope: &[u8]) -> String {
        self.evaluate_ast_in_scope(ast_bytes, row_scope_locals(row_scope))
    }

    /// Evaluates a binary-encoded Protobuf CEL Expr AST with string-valued `locals`.
    ///
    /// A local shadows the state key of the same name, so a caller can evaluate a
    /// rule against a candidate value that has not been written to the store.
    pub fn evaluate_ast_with_locals(
        &self,
        ast_bytes: &[u8],
        locals: &[(String, String)],
    ) -> String {
        let locals = locals
            .iter()
            .map(|(name, value)| {
                (name.clone(), ast_evaluator::EvaluatedValue::String(value.clone()))
            })
            .collect();
        self.evaluate_ast_in_scope(ast_bytes, locals)
    }

    /// Evaluates `ast_bytes` with `locals` in scope; an empty or unparseable AST
    /// and an evaluation error all yield the empty string.
    fn evaluate_ast_in_scope(
        &self,
        ast_bytes: &[u8],
        locals: Vec<(String, ast_evaluator::EvaluatedValue)>,
    ) -> String {
        self.evaluate_value_in_scope(ast_bytes, locals)
            .map(|res| res.coerce_to_string())
            .unwrap_or_default()
    }

    /// [`AotEngine::evaluate_state_writes`] with `locals` already decoded. An
    /// empty or unparseable AST, or an evaluation error, writes nothing (an
    /// empty scalar `value`).
    pub fn evaluate_state_writes_in_scope(
        &self,
        ast_bytes: &[u8],
        locals: Vec<(String, ast_evaluator::EvaluatedValue)>,
    ) -> EvaluatedStateWrites {
        self.evaluate_value_in_scope(ast_bytes, locals)
            .map(|res| EvaluatedStateWrites::from_value(&res))
            .unwrap_or_default()
    }

    /// The typed result of `ast_bytes` with `locals` in scope, or `None` for
    /// an empty or unparseable AST or an evaluation error.
    fn evaluate_value_in_scope(
        &self,
        ast_bytes: &[u8],
        locals: Vec<(String, ast_evaluator::EvaluatedValue)>,
    ) -> Option<ast_evaluator::EvaluatedValue> {
        if ast_bytes.is_empty() {
            return None;
        }
        let proto_ast = ProtoExpr::parse(ast_bytes).ok()?;
        let mut evaluator = ast_evaluator::AstEvaluator::new(self.state_store.clone());
        for (name, value) in locals {
            evaluator.set_local_variable(name, value);
        }
        match evaluator.evaluate(&proto_ast) {
            Ok(res) => Some(res),
            Err(e) => {
                aether_warn!("[Aether AST Error] Failed to evaluate AST: {}", e);
                None
            }
        }
    }

    /// Evaluates the `Action.commands_ref` AST in `ast_bytes` with `locals` in
    /// scope and returns the commands it names as a cursor command list. An
    /// empty or unparseable AST, or an evaluation error, names no commands.
    pub fn resolve_commands_ref_in_scope(
        &self,
        ast_bytes: &[u8],
        locals: Vec<(String, ast_evaluator::EvaluatedValue)>,
    ) -> Vec<u8> {
        let value = match ProtoExpr::parse(ast_bytes) {
            Ok(ast) if !ast_bytes.is_empty() => {
                let mut evaluator = ast_evaluator::AstEvaluator::new(self.state_store.clone());
                for (name, value) in locals {
                    evaluator.set_local_variable(name, value);
                }
                evaluator.evaluate(&ast).unwrap_or_else(|e| {
                    aether_warn!("commands_ref: evaluation failed: {}", e);
                    ast_evaluator::EvaluatedValue::Null
                })
            }
            _ => ast_evaluator::EvaluatedValue::Null,
        };
        self.state_store.command_list_cursor_for(&value)
    }

    /// Moves every queued plugin call out of the engine.
    fn drain_pending_plugin_calls(&self) -> Vec<layout_proto::PluginCall> {
        std::mem::take(&mut *self.pending_plugin_calls.lock_recover())
    }

    /// Appends plugin calls produced outside a scripted response.
    #[cfg(feature = "boa_scripting")]
    fn queue_plugin_calls(&self, calls: Vec<layout_proto::PluginCall>) {
        if calls.is_empty() {
            return;
        }
        self.pending_plugin_calls.lock_recover().extend(calls);
    }

    fn flush_derivation_response(
        &self,
        viewport_state: &AetherHostState,
        namespace_id: Option<&str>,
    ) -> Vec<u8> {
        self.run_state_derivation_internal(viewport_state, namespace_id);
        let mut resp = ScriptExecutionResponse::new();
        resp.plugin_calls_mut().extend(self.drain_pending_plugin_calls());
        #[cfg(feature = "boa_scripting")]
        resp.plugin_calls_mut().extend(BoaRuntime::flush_plugin_queue());
        resp.serialize().unwrap_or_default()
    }

    /// Evaluates a compiled `script_module` with `run`, once per screen as on
    /// the web: after that a state change, or a second request from the host,
    /// recomputes only its derived values (`__ae_derive`). Evaluating it again
    /// would repeat its top-level statements and reset its module-level
    /// variables. The realm says whether it still holds this module: another
    /// screen's may have replaced it, or the realm may have been rebuilt. A
    /// newly applied layout starts over
    /// (`StateStore::forget_evaluated_module`), and any other script is
    /// evaluated every time.
    #[cfg(feature = "boa_scripting")]
    fn evaluate_module_once<T>(
        &self,
        script: &str,
        run: impl Fn(&str) -> Result<T, String>,
        text_of: impl Fn(&T) -> &str,
    ) -> Result<T, String> {
        use std::hash::{Hash, Hasher};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);

        if !script.starts_with("(function(){") {
            return run(script);
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        script.hash(&mut hasher);
        let hash = hasher.finish();
        let evaluated = *self.state_store.evaluated_module.lock_recover();
        if let Some((_, mark)) = evaluated.filter(|(text, _)| *text == hash) {
            let derive =
                if script.contains("__ae_derive") { "Aether.helpers.__ae_derive();" } else { "" };
            let outcome = run(&format!(
                "(function(){{if(globalThis.__ae_module!=={mark})return 'stale';\
                 {derive}return 'derived'}})()"
            ));
            if !matches!(&outcome, Ok(value) if text_of(value) == "stale") {
                return outcome;
            }
        }
        let outcome = run(script)?;
        let mark = NEXT.fetch_add(1, Ordering::Relaxed);
        if run(&format!("globalThis.__ae_module={mark};")).is_ok() {
            *self.state_store.evaluated_module.lock_recover() = Some((hash, mark));
        }
        Ok(outcome)
    }

    fn run_state_derivation_internal(
        &self,
        viewport_state: &AetherHostState,
        namespace_id: Option<&str>,
    ) {
        let script = viewport_state.get_script_module();
        if script.is_empty() {
            viewport_state.has_state_derivation.store(false, std::sync::atomic::Ordering::Relaxed);
            return;
        }

        #[cfg(feature = "boa_scripting")]
        {
            // The `input` proxy is part of the runtime bootstrap, so a trusted host
            // screen's module runs in the trusted realm while an MCP App guest or an
            // untrusted route runs in its isolated untrusted realm.
            let (namespace_id, is_trusted) =
                if let Some((guest_ns, guest_trusted)) = self.state_store.mcp_app_guest_realm() {
                    (guest_ns, guest_trusted)
                } else if self.state_store.is_route_trusted() {
                    ("system".to_string(), true)
                } else {
                    let ns = namespace_id
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .or_else(|| {
                            self.state_store
                                .get_state("sys.active_route".to_string())
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| "default_static".to_string());
                    (ns, false)
                };
            let run = |text: &str| {
                BoaRuntime::execute_sandboxed_collect_with_state_access(
                    text,
                    self.state_store.clone(),
                    self.layout_cache.clone(),
                    namespace_id.clone(),
                    is_trusted,
                    &[],
                )
            };
            let outcome = self.evaluate_module_once(&script, run, |(result, _, _)| result.as_str());
            match outcome {
                Ok((_, calls, touched_state)) => {
                    let has_derivation = touched_state || !calls.is_empty();
                    viewport_state
                        .has_state_derivation
                        .store(has_derivation, std::sync::atomic::Ordering::Relaxed);
                    self.queue_plugin_calls(calls);
                    // Clear any previous sandbox error now that it succeeded.
                    self.state_store.set_state("_error.sandbox".to_string(), "".to_string());
                }
                Err(e) => {
                    viewport_state
                        .has_state_derivation
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    aether_warn!("[Aether Scripting Error] run_state_derivation failed: {}", e);
                    self.state_store.set_state("_error.sandbox".to_string(), e);
                }
            }
        }
    }

    fn resolve_plugin_result_internal(&self, result_bytes: &[u8]) {
        let Ok(result) = layout_proto::PluginResult::parse(result_bytes) else {
            aether_warn!("[resolve_plugin_result Error] Failed to parse PluginResult proto");
            return;
        };
        #[cfg(feature = "boa_scripting")]
        {
            match BoaRuntime::resolve_callback(
                result,
                self.state_store.clone(),
                self.layout_cache.clone(),
            ) {
                Ok(calls) => self.queue_plugin_calls(calls),
                Err(e) => {
                    aether_warn!("[resolve_plugin_result Error] {}", e);
                }
            }
        }
        #[cfg(not(feature = "boa_scripting"))]
        {
            let _ = result;
        }
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AotEngine {
    /// Resolves an asynchronous native plugin callback back to the JS runtime
    /// using a serialized `PluginResult` protobuf message.
    /// Plugin calls the callback queues are held in the engine until the next
    /// response is built; use `resolve_plugin_result_and_flush` to get them
    /// immediately.
    pub fn resolve_plugin_result(&self, result_bytes: Vec<u8>) {
        self.resolve_plugin_result_internal(&result_bytes);
    }

    /// Like `resolve_plugin_result`, but returns a serialized
    /// `ScriptExecutionResponse` carrying every plugin call now pending, so a
    /// callback that chains into another plugin invocation is dispatched
    /// without waiting for an unrelated script to run.
    pub fn resolve_plugin_result_and_flush(&self, result_bytes: Vec<u8>) -> Vec<u8> {
        self.resolve_plugin_result_internal(&result_bytes);
        let mut resp = ScriptExecutionResponse::new();
        resp.plugin_calls_mut().extend(self.drain_pending_plugin_calls());
        resp.serialize().unwrap_or_default()
    }

    /// Delivers a JSON-RPC 2.0 reply (`reply_json`) from the `<McpApp>` host bridge back to the
    /// pending `Aether.mcpApp.*` Promise (`callback_id`) inside the guest Boa realm, returning a
    /// serialized `ScriptExecutionResponse` with any chained plugin calls.
    pub fn mcp_app_resolve_guest_reply(&self, callback_id: String, reply_json: String) -> Vec<u8> {
        if callback_id.is_empty() {
            return Vec::new();
        }
        let mut http = layout_proto::HttpFetchResponse::new();
        http.set_status(200);
        http.set_body(reply_json);
        let mut res = layout_proto::PluginResult::new();
        res.set_callback_id(callback_id);
        res.set_http(http);
        let Ok(bytes) = res.serialize() else {
            return Vec::new();
        };
        self.resolve_plugin_result_and_flush(bytes.to_vec())
    }

    /// Runs `Aether.mcpApp.onTeardown` callbacks in the guest realm, rejects any remaining pending
    /// `Aether.mcpApp.*` Promises, marks `mcp.active = false` on the guest store, and retires the
    /// isolated Boa realm for this embed.
    pub fn mcp_app_invoke_guest_teardown(&self) {
        #[cfg(feature = "boa_scripting")]
        {
            if let Some((guest_ns, guest_trusted)) = self.state_store.mcp_app_guest_realm() {
                if let Ok((_, calls)) = BoaRuntime::execute_sandboxed_collect(
                    "if (typeof __aether_invoke_mcp_teardown__ === 'function') __aether_invoke_mcp_teardown__();",
                    self.state_store.clone(),
                    self.layout_cache.clone(),
                    guest_ns.clone(),
                    guest_trusted,
                    &[],
                ) {
                    self.queue_plugin_calls(calls);
                }
                self.state_store.mcp_app_mark_inactive();
                BoaRuntime::retire_realm(&guest_ns, guest_trusted);
                return;
            }
        }
        self.state_store.mcp_app_mark_inactive();
    }

    // Loads and evaluates a shared JavaScript helper bundle in the persistent context
    pub fn load_js_bundle(&self, bundle_js: String) -> Result<(), AetherError> {
        #[cfg(feature = "boa_scripting")]
        {
            if let Some((guest_ns, guest_trusted)) = self.state_store.mcp_app_guest_realm() {
                return match BoaRuntime::execute_module(
                    &bundle_js,
                    self.state_store.clone(),
                    self.layout_cache.clone(),
                    guest_ns,
                    guest_trusted,
                ) {
                    Ok(_) => {
                        self.queue_plugin_calls(BoaRuntime::flush_plugin_queue());
                        Ok(())
                    }
                    Err(e) => Err(AetherError::ScriptError {
                        details: format!("Failed to evaluate JS bundle: {}", e),
                    }),
                };
            }
            match BoaRuntime::execute_raw(
                &bundle_js,
                self.state_store.clone(),
                self.layout_cache.clone(),
                "system".to_string(),
            ) {
                Ok(_) => Ok(()),
                Err(e) => Err(AetherError::ScriptError {
                    details: format!("Failed to evaluate JS bundle: {}", e),
                }),
            }
        }
        #[cfg(not(feature = "boa_scripting"))]
        {
            let _ = bundle_js;
            Err(AetherError::ScriptError { details: "Scripting is disabled".to_string() })
        }
    }

    pub fn load_js_package_from_cache(&self, package_name: String) -> Result<(), AetherError> {
        let cache = self.layout_cache.clone().ok_or_else(|| AetherError::DatabaseError {
            details: "Storage provider not initialized".to_string(),
        })?;
        // The bundle is only evaluated once its fingerprint matches the one
        // recorded by `register_js_bundle`; a tampered cache row is an error,
        // not code.
        let content = cache.load_verified_js_bundle(&package_name)?;
        self.load_js_bundle(content)
    }
}
