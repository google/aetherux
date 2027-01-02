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

pub extern crate aether_host_resolver;
pub extern crate aether_host_resolver as aether_core;
pub extern crate aether_push as push;
pub extern crate aether_web_ssr;
pub extern crate layout_rust_proto;
#[cfg(not(feature = "bazel"))]
use aether_web_ssr::ProtoParse as _;
pub use protobuf;
#[cfg(feature = "bazel")]
use protobuf::Parse as _;

pub use crate as aether_server;

pub mod auth;
pub mod backend_proxy;
pub mod compression;
pub mod config;
pub mod css;
pub mod diagnostics;
pub mod docs_i18n;
pub mod dynamic_state;
pub mod error;
pub mod ffi;
pub mod file_watcher;
pub mod handlers;
pub mod jit;
pub mod locale_prefix;
pub mod logger;
pub mod mcp_apps;
pub mod negotiate;
pub mod route_scripts;
pub mod runtime_logs;
pub mod script_provenance;
pub mod security;
pub mod state;
pub mod static_cache;

use aether_host_resolver::HostResolver;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tower::ServiceExt;

use config::ServerConfig;
use state::ServerState;

/// Server execution mode when embedding [`Server`] in-process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Development,
    Production,
}

impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::Development => "development",
            Mode::Production => "production",
        }
    }
}

/// Request metadata passed to [`LayoutProvider::layout`].
#[derive(Clone, Debug, Default)]
pub struct RequestParts {
    pub route: String,
    pub query: Option<String>,
    pub headers: Vec<(String, String)>,
}

impl RequestParts {
    pub fn from_headers_and_query(
        route: &str,
        headers: &axum::http::HeaderMap,
        query: Option<&str>,
    ) -> Self {
        let mut pairs = Vec::with_capacity(headers.len());
        for (name, val) in headers.iter() {
            if let Ok(v) = val.to_str() {
                pairs.push((name.as_str().to_string(), v.to_string()));
            }
        }
        let normalized_route =
            if route.starts_with('/') { route.to_string() } else { format!("/{route}") };
        Self { route: normalized_route, query: query.map(str::to_string), headers: pairs }
    }

    /// Look up a request header value by name (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// Look up a cookie value by name from the `Cookie` request header.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        for (k, v) in &self.headers {
            if k.eq_ignore_ascii_case("cookie") {
                for part in v.split(';') {
                    let trimmed = part.trim();
                    if let Some((ck, cv)) = trimmed.split_once('=') {
                        if ck.trim() == name {
                            return Some(cv.trim());
                        }
                    }
                }
            }
        }
        None
    }
}

/// A compiled `UIScreen` protobuf and cache key returned by a [`LayoutProvider`].
#[derive(Clone, Debug)]
pub struct ProvidedLayout {
    pub screen_bytes: Vec<u8>,
    pub cache_key: String,
    pub provenance: script_provenance::ScriptProvenance,
    pub source_path: Option<PathBuf>,
}

impl ProvidedLayout {
    /// Creates a runtime-supplied layout (default provenance:
    /// [`script_provenance::ScriptProvenance::Runtime`]).
    pub fn new(screen_bytes: Vec<u8>, cache_key: impl Into<String>) -> Self {
        Self {
            screen_bytes,
            cache_key: cache_key.into(),
            provenance: script_provenance::ScriptProvenance::Runtime,
            source_path: None,
        }
    }

    /// Marks this layout as compiled from a checked-in source file inside the app's
    /// `src/` or `dist/` tree (verified against
    /// [`script_provenance::can_execute_script_on_server`]).
    pub fn from_checked_in_source(
        screen_bytes: Vec<u8>,
        cache_key: impl Into<String>,
        source_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            screen_bytes,
            cache_key: cache_key.into(),
            provenance: script_provenance::ScriptProvenance::CheckedInSource,
            source_path: Some(source_path.into()),
        }
    }
}

/// Hook for supplying request-time or session-scoped `UIScreen` layouts before Aether's
/// three-tier file/bundle resolver runs.
pub trait LayoutProvider: Send + Sync + 'static {
    fn layout(&self, route: &str, req: &RequestParts) -> Option<ProvidedLayout>;
}

impl<F> LayoutProvider for F
where
    F: Fn(&str, &RequestParts) -> Option<ProvidedLayout> + Send + Sync + 'static,
{
    fn layout(&self, route: &str, req: &RequestParts) -> Option<ProvidedLayout> {
        (self)(route, req)
    }
}

/// Error returned when initializing or invoking an embedded [`Server`].
#[derive(Clone, Debug)]
pub struct ServerError {
    pub message: String,
}

impl ServerError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ServerError {}

/// Builder for an in-process [`Server`].
pub struct ServerBuilder {
    app_root: PathBuf,
    mode: Mode,
    authenticator: Option<Arc<dyn auth::Authenticator>>,
    layout_provider: Option<Arc<dyn LayoutProvider>>,
    push_token_store: Option<Arc<dyn push::PushTokenStore>>,
}

impl ServerBuilder {
    pub fn new(app_root: impl Into<PathBuf>) -> Self {
        Self {
            app_root: app_root.into(),
            mode: Mode::Production,
            authenticator: None,
            layout_provider: None,
            push_token_store: None,
        }
    }

    pub fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    pub fn authenticator<A: auth::Authenticator + 'static>(mut self, authenticator: A) -> Self {
        self.authenticator = Some(Arc::new(authenticator));
        self
    }

    pub fn authenticator_arc(mut self, authenticator: Arc<dyn auth::Authenticator>) -> Self {
        self.authenticator = Some(authenticator);
        self
    }

    pub fn layout_provider<P: LayoutProvider>(mut self, provider: P) -> Self {
        self.layout_provider = Some(Arc::new(provider));
        self
    }

    pub fn layout_provider_arc(mut self, provider: Arc<dyn LayoutProvider>) -> Self {
        self.layout_provider = Some(provider);
        self
    }

    pub fn push_token_store<S: push::PushTokenStore>(mut self, store: S) -> Self {
        self.push_token_store = Some(Arc::new(store));
        self
    }

    pub fn push_token_store_arc(mut self, store: Arc<dyn push::PushTokenStore>) -> Self {
        self.push_token_store = Some(store);
        self
    }

    pub fn build(self) -> Result<Server, ServerError> {
        let project_root = self.app_root;
        if std::env::var_os("AETHER_ROOT").is_none() {
            std::env::set_var("AETHER_ROOT", &project_root);
        }

        let (app_config_path, base_dir) = config::resolve_app_config_path_raw(&project_root);
        let mut app_cfg = config::AppConfig::default();
        let mut config = if app_config_path.exists() {
            let content = std::fs::read_to_string(&app_config_path).map_err(|e| {
                ServerError::new(format!("Failed to read {}: {}", app_config_path.display(), e))
            })?;
            app_cfg = serde_json::from_str::<config::AppConfig>(&content).unwrap_or_default();
            serde_json::from_str::<ServerConfig>(&content).map_err(|e| {
                ServerError::new(format!("Failed to parse {}: {}", app_config_path.display(), e))
            })?
        } else {
            ServerConfig::default()
        };
        app_cfg.app_config_path = app_config_path.clone();
        app_cfg.base_dir = base_dir;
        app_cfg.normalize_base_path();

        let mode_str = self.mode.as_str().to_string();
        if let Err(errors) = auth::config::validate_app_config(&app_cfg, &mode_str) {
            return Err(ServerError::new(format!(
                "Invalid server.auth configuration in aether_app_config.json: {}",
                errors.join("; ")
            )));
        }
        if app_config_path.exists() {
            if let Ok(mut guard) = config::APP_CONFIG_CACHE.write() {
                *guard = Some(Arc::new(app_cfg));
            }
        }

        let dist_dir_candidate = project_root.join("dist");
        if dist_dir_candidate.exists() {
            config.routing.dist_dir = dist_dir_candidate.to_string_lossy().to_string();
        } else {
            config.routing.dist_dir = config::server_paths().dist_dir.to_string_lossy().to_string();
        }

        jit::web::reload_native_views_cache();
        dynamic_state::preload_mock_data(&project_root, &config.routing.src_dir);

        let dist_dir_path = if std::path::Path::new(&config.routing.dist_dir).is_absolute() {
            PathBuf::from(&config.routing.dist_dir)
        } else {
            project_root.join(&config.routing.dist_dir)
        };

        let manifest_path = dist_dir_path.join("image_metadata.json");
        if manifest_path.exists() {
            let _ = aether_web_ssr::load_image_metadata_manifest_with_root(
                &manifest_path,
                Some(&project_root),
            );
        }

        let (hot_reload_tx, _) = tokio::sync::broadcast::channel::<String>(256);
        let comp_mode = match self.mode {
            Mode::Development => aether_web_ssr::CompilationMode::Development,
            Mode::Production => aether_web_ssr::CompilationMode::Production,
        };
        let atomic_registry = {
            let dist_styles_dir = dist_dir_path.join("_aether/styles");
            let atomic_latest_pb = dist_styles_dir.join("aether.atomic.latest.pb");
            let frozen = if atomic_latest_pb.exists() {
                if let Ok(bytes) = std::fs::read(&atomic_latest_pb) {
                    if let Ok(sheet) = layout_rust_proto::StyleSheet::parse(&bytes) {
                        aether_web_ssr::FrozenAtomicRegistry::from_stylesheet(&sheet, comp_mode)
                    } else {
                        aether_web_ssr::FrozenAtomicRegistry::new(comp_mode)
                    }
                } else {
                    aether_web_ssr::FrozenAtomicRegistry::new(comp_mode)
                }
            } else {
                aether_web_ssr::FrozenAtomicRegistry::new(comp_mode)
            };
            let frozen = frozen.with_web_styles_from_dir(&dist_styles_dir);
            Arc::new(RwLock::new(frozen))
        };

        let compression_dict = compression::load_compression_dictionary(
            &project_root,
            &dist_dir_path,
            config.compression_dictionary_path(),
        )
        .map(Arc::new);

        let log_buffer = Arc::new(runtime_logs::LogBuffer::new(2000, None));
        let resolver = Arc::new(HostResolver::new());

        let state = ServerState {
            resolver,
            hot_reload_tx: Some(hot_reload_tx),
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: config.clone(),
            atomic_registry,
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: mode_str,
            project_root: project_root.clone(),
            aether_root: project_root.clone(),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict,
            log_buffer,
            authenticator: self.authenticator,
            layout_provider: self.layout_provider,
            push_token_store: self
                .push_token_store
                .unwrap_or_else(|| Arc::new(push::InMemoryPushTokenStore::new())),
            sse_subscribe_tokens: Arc::new(state::SseSubscribeTokenStore::new()),
        };

        if jit::web::init_runtime_cache(
            &project_root,
            &config.routing.dist_dir,
            &state.runtime_cache,
        )
        .is_err()
        {
            // An embedder with no built app (pages from a `LayoutProvider`)
            // renders with the preview runtime. The `aether_server` binary
            // instead refuses to serve an app without its own runtime.
            {
                let content = aether_web_assets::EMBEDDED_PREVIEW_RUNTIME_JS;
                let hash = format!(
                    "{:08x}",
                    (aether_web_ssr::fnv1a_hash_bytes(content.as_bytes()) & 0xFFFF_FFFF) as u32
                );
                if let Ok(mut guard) = state.runtime_cache.write() {
                    *guard = Some(state::RuntimeCacheEntry { content: content.to_string(), hash });
                }
            }
        }
        let _ = jit::engine::init_styles_cache(&project_root, &config.routing.dist_dir);
        if dist_dir_path.exists() {
            jit::preload_all_layouts(&state);
        }

        let router = handlers::build_router(state.clone());

        Ok(Server { state, router })
    }
}

fn sync_runtime() -> Result<&'static tokio::runtime::Runtime, ServerError> {
    static SYNC_RT: std::sync::OnceLock<Result<tokio::runtime::Runtime, String>> =
        std::sync::OnceLock::new();
    match SYNC_RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to build Tokio runtime: {e}"))
    }) {
        Ok(rt) => Ok(rt),
        Err(msg) => Err(ServerError::new(msg.clone())),
    }
}

/// Embedded Aether HTTP server and router.
#[derive(Clone)]
pub struct Server {
    state: ServerState,
    router: axum::Router,
}

impl Server {
    pub fn builder(app_root: impl Into<PathBuf>) -> ServerBuilder {
        ServerBuilder::new(app_root)
    }

    pub fn router(&self) -> axum::Router {
        self.router.clone()
    }

    pub fn state(&self) -> &ServerState {
        &self.state
    }

    pub fn push_token_store(&self) -> &Arc<dyn push::PushTokenStore> {
        &self.state.push_token_store
    }

    /// Publishes a JSON or Protobuf update payload to all subscribers on `channel`.
    /// Returns the number of matching active subscribers notified.
    pub fn publish(&self, channel: &str, payload: &[u8]) -> Result<usize, ServerError> {
        handlers::subscribe::publish_to_channel(&self.state, channel, payload)
            .map_err(ServerError::new)
    }

    pub async fn handle(
        &self,
        request: axum::http::Request<axum::body::Body>,
    ) -> Result<axum::http::Response<axum::body::Body>, std::convert::Infallible> {
        self.router.clone().oneshot(request).await
    }

    /// Synchronously dispatch an HTTP request through the Aether router.
    /// Safe to call both from non-Tokio threads (C/C++/Go/JVM FFI) and from inside an active
    /// Tokio runtime.
    pub fn handle_sync(
        &self,
        request: axum::http::Request<Vec<u8>>,
    ) -> Result<axum::http::Response<Vec<u8>>, ServerError> {
        let (parts, body_bytes) = request.into_parts();
        let axum_req = axum::http::Request::from_parts(parts, axum::body::Body::from(body_bytes));
        let router = self.router.clone();
        let rt = sync_runtime()?;

        let run = move || -> Result<axum::http::Response<Vec<u8>>, ServerError> {
            rt.block_on(async move {
                let resp = router
                    .oneshot(axum_req)
                    .await
                    .map_err(|e| ServerError::new(format!("Router dispatch failed: {e}")))?;
                let (resp_parts, resp_body) = resp.into_parts();
                let bytes = axum::body::to_bytes(resp_body, usize::MAX)
                    .await
                    .map_err(|e| ServerError::new(format!("Failed to read response body: {e}")))?;
                Ok(axum::http::Response::from_parts(resp_parts, bytes.to_vec()))
            })
        };

        if tokio::runtime::Handle::try_current().is_ok() {
            std::thread::scope(|s| {
                s.spawn(run)
                    .join()
                    .map_err(|_| ServerError::new("Server worker thread panicked"))?
            })
        } else {
            run()
        }
    }

    /// Transcodes a `TreePatches` protobuf into a [`aether_web_ssr::WebTreePatchBundle`]
    /// for `route` and registers its generated route script delta so the browser can
    /// import it by URL under CSP (`'self'`, no `eval`).
    pub fn web_patches(
        &self,
        route: &str,
        tree_patches: &layout_rust_proto::TreePatches,
    ) -> Result<aether_web_ssr::WebTreePatchBundle, ServerError> {
        let app_cfg = config::get_cached_app_config();
        let is_dev = self.state.mode == "development";
        let route_trusted = app_cfg.is_route_trusted(route);
        // Runtime-supplied tree patches carrying executable scripts never run
        // trusted in production (§4.3).
        let is_trusted = route_trusted
            && (is_dev || !script_provenance::patches_carry_executable_scripts(tree_patches));
        let mut effective_patches = tree_patches.to_owned();
        if !is_trusted {
            jit::web::prune_untrusted_native_view_capabilities_on_patches(
                &mut effective_patches,
                route,
                &app_cfg,
            );
        }
        let frozen = self.state.atomic_registry.read().map(|g| g.clone()).unwrap_or_else(|_| {
            aether_web_ssr::FrozenAtomicRegistry::new(if is_dev {
                aether_web_ssr::CompilationMode::Development
            } else {
                aether_web_ssr::CompilationMode::Production
            })
        });
        let bundle = aether_web_ssr::transcode_tree_patches(
            &effective_patches,
            route,
            "{}",
            is_dev,
            &frozen,
            is_trusted,
        )
        .map_err(ServerError::new)?;
        let patch_route = aether_web_ssr::tree_patch_script_route(route);
        crate::route_scripts::register(&patch_route, &bundle.route_scripts);
        Ok(bundle)
    }

    /// Like [`Server::web_patches`], returning the JSON value suitable for embedding
    /// under `tree_patches` in an HTTP action response. Includes `tree_patches_proto`
    /// (base64-encoded `TreePatches` protobuf) so Android and iOS clients can also
    /// decode and apply the same envelope without a full screen reload.
    pub fn web_patches_json(
        &self,
        route: &str,
        tree_patches: &layout_rust_proto::TreePatches,
    ) -> Result<serde_json::Value, ServerError> {
        use aether_web_ssr::ProtoSerialize as _;
        let app_cfg = config::get_cached_app_config();
        let is_dev = self.state.mode == "development";
        let is_trusted = app_cfg.is_route_trusted(route)
            && (is_dev || !script_provenance::patches_carry_executable_scripts(tree_patches));
        let mut effective_patches = tree_patches.to_owned();
        if !is_trusted {
            jit::web::prune_untrusted_native_view_capabilities_on_patches(
                &mut effective_patches,
                route,
                &app_cfg,
            );
        }
        let frozen = self.state.atomic_registry.read().map(|g| g.clone()).unwrap_or_else(|_| {
            aether_web_ssr::FrozenAtomicRegistry::new(if is_dev {
                aether_web_ssr::CompilationMode::Development
            } else {
                aether_web_ssr::CompilationMode::Production
            })
        });
        let bundle = aether_web_ssr::transcode_tree_patches(
            &effective_patches,
            route,
            "{}",
            is_dev,
            &frozen,
            is_trusted,
        )
        .map_err(ServerError::new)?;
        let patch_route = aether_web_ssr::tree_patch_script_route(route);
        crate::route_scripts::register(&patch_route, &bundle.route_scripts);
        let mut val = serde_json::to_value(&bundle).map_err(|e| {
            ServerError::new(format!("Failed to serialize WebTreePatchBundle: {e}"))
        })?;
        if let serde_json::Value::Object(ref mut map) = val {
            if let Ok(bytes) = effective_patches.serialize() {
                if !bytes.is_empty() {
                    map.insert(
                        "tree_patches_proto".to_string(),
                        serde_json::Value::String(compression::base64_encode(&bytes)),
                    );
                }
            }
        }
        Ok(val)
    }

    /// The app's `src/` and `dist/` directories.
    fn source_dirs(&self) -> (PathBuf, PathBuf) {
        let src_dir = self.state.project_root.join(&self.state.config.routing.src_dir);
        let p = PathBuf::from(&self.state.config.routing.dist_dir);
        let dist_dir = if p.is_absolute() { p } else { self.state.project_root.join(p) };
        (src_dir, dist_dir)
    }

    /// Draws a checked-in route file a native view package claims (`aot.route_extensions`,
    /// `chart.d3.js`) under `src/` (or `dist/`) with the package's ahead-of-time compiler into
    /// a zero-JS `UIScreen` protobuf (`NodeType::Svg` + `SvgHitRegion`s), strictly enforcing
    /// checked-in provenance. `inputs` are the compiler's props (`aot.inputs`).
    pub fn compile_native_view_screen(
        &self,
        rel_src_path: &std::path::Path,
        inputs: serde_json::Map<String, serde_json::Value>,
    ) -> Result<Vec<u8>, ServerError> {
        use aether_web_ssr::ProtoSerialize as _;
        let (src_dir, dist_dir) = self.source_dirs();
        let mut req = jit::aot_route::AotRouteRequest::checked_in(rel_src_path);
        req.inputs = inputs;
        let route =
            jit::aot_route::compile_checked_in(&self.state.project_root, &src_dir, &dist_dir, &req)
                .map_err(|e| ServerError::new(e.to_string()))?;
        let screen = jit::aot_route::build_screen("", "", &route, None);
        screen
            .serialize()
            .map(|b| b.to_vec())
            .map_err(|e| ServerError::new(format!("Failed to serialize route UIScreen: {e}")))
    }

    /// Draws a checked-in route file like [`Self::compile_native_view_screen`] into an
    /// incremental `ActionResponse` (`TreePatches` `UpdateNode` on `node_id` + optional
    /// `StateDelta`), strictly enforcing checked-in provenance.
    pub fn compile_native_view_action_response(
        &self,
        rel_src_path: &std::path::Path,
        node_id: &str,
        inputs: serde_json::Map<String, serde_json::Value>,
        state_updates: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<layout_rust_proto::ActionResponse, ServerError> {
        let (src_dir, dist_dir) = self.source_dirs();
        let mut req = jit::aot_route::AotRouteRequest::checked_in(rel_src_path);
        req.inputs = inputs;
        let route =
            jit::aot_route::compile_checked_in(&self.state.project_root, &src_dir, &dist_dir, &req)
                .map_err(|e| ServerError::new(e.to_string()))?;
        Ok(jit::aot_route::build_action_response(node_id, &route, state_updates))
    }
}

/// Held by the tests that build a `Server` and by those that read the process-wide state
/// building one replaces (the app config and mock data caches). Tests run on parallel
/// threads, so without it one test's `Server::builder` swaps that state under another.
#[cfg(test)]
pub(crate) static SERVER_GLOBALS_TEST_LOCK: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod h2c_tests {
    use super::*;
    use axum::http::{Request, StatusCode};
    use config::resolve_project_root;
    use hyper_util::rt::TokioExecutor;
    use hyper_util::server::conn::auto::Builder as AutoConnBuilder;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_auto_connection_builder_h2c_and_http1() {
        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let project_root = resolve_project_root();
        let config = ServerConfig::default();
        let resolver = Arc::new(HostResolver::new());
        let atomic_registry = Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        )));

        let is_ready = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let active_sse_clients = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let connected_clients = Arc::new(RwLock::new(HashMap::new()));
        let next_sse_counter = Arc::new(std::sync::atomic::AtomicU64::new(1));

        let state = ServerState {
            resolver: resolver.clone(),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: config.clone(),
            atomic_registry,
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "development".to_string(),
            project_root: project_root.clone(),
            aether_root: project_root.clone(),
            is_ready: is_ready.clone(),
            active_sse_clients: active_sse_clients.clone(),
            connected_clients: connected_clients.clone(),
            next_sse_counter: next_sse_counter.clone(),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };

        let app = handlers::build_router(state);

        // 1. Verify router dispatch
        let req = Request::builder()
            .uri("/_aether/api/v1/client_versions")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 2. Verify health probes (/healthz and /readyz)
        let req_healthz =
            Request::builder().uri("/healthz").body(axum::body::Body::empty()).unwrap();
        let resp_healthz = app.clone().oneshot(req_healthz).await.unwrap();
        assert_eq!(resp_healthz.status(), StatusCode::OK);

        let req_readyz = Request::builder().uri("/readyz").body(axum::body::Body::empty()).unwrap();
        let resp_readyz = app.clone().oneshot(req_readyz).await.unwrap();
        assert_eq!(resp_readyz.status(), StatusCode::OK);

        // When base_path is configured (/_aether), GET / redirects to base_path.
        let mut cfg_with_bp = (*crate::config::get_cached_app_config()).clone();
        cfg_with_bp.base_path = "/_aether".to_string();
        let base_path_cfg = crate::config::override_app_config_for_test(cfg_with_bp);
        let req_root = Request::builder().uri("/").body(axum::body::Body::empty()).unwrap();
        let resp_root = app.clone().oneshot(req_root).await.unwrap();
        assert_eq!(resp_root.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(resp_root.headers().get("location").unwrap(), "/_aether");

        let req_root_query =
            Request::builder().uri("/?theme=dark").body(axum::body::Body::empty()).unwrap();
        let resp_root_query = app.clone().oneshot(req_root_query).await.unwrap();
        drop(base_path_cfg);
        assert_eq!(resp_root_query.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(resp_root_query.headers().get("location").unwrap(), "/_aether?theme=dark");

        // Routes have no JSON transport: `<route>.json` is a plain 404 (never
        // the route's page), even when the client asks for JSON.
        for uri in ["/index.json", "/docs/intro.json", "/no/such/route.json"] {
            let req = Request::builder()
                .uri(uri)
                .header("accept", "application/json")
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri}");
        }

        // Verify security headers
        assert_eq!(resp_healthz.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(resp_healthz.headers().get("x-frame-options").unwrap(), "SAMEORIGIN");
        // Only HTML pages carry a Content Security Policy.
        assert!(resp_healthz.headers().get("content-security-policy").is_none());

        // The dev CSP violation report endpoint accepts reports.
        let req_report = Request::builder()
            .method("POST")
            .uri("/_aether/api/dev/csp-report")
            .header("content-type", "application/csp-report")
            .body(axum::body::Body::from(
                r#"{"csp-report":{"document-uri":"http://localhost/","effective-directive":"script-src-elem","blocked-uri":"inline"}}"#,
            ))
            .unwrap();
        let resp_report = app.clone().oneshot(req_report).await.unwrap();
        assert_eq!(resp_report.status(), StatusCode::NO_CONTENT);

        // 3. Verify AutoConnBuilder with HTTP/2 CONNECT protocol configuration initializes cleanly
        let mut auto_builder = AutoConnBuilder::new(TokioExecutor::new());
        auto_builder.http2().enable_connect_protocol();
    }

    #[tokio::test]
    async fn test_connected_clients_api_and_lifecycle() {
        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let project_root = resolve_project_root();
        let config = ServerConfig::default();
        let resolver = Arc::new(HostResolver::new());
        let atomic_registry = Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        )));

        let is_ready = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let active_sse_clients = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let connected_clients = Arc::new(RwLock::new(HashMap::new()));
        let next_sse_counter = Arc::new(std::sync::atomic::AtomicU64::new(1));

        let state = ServerState {
            resolver: resolver.clone(),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: config.clone(),
            atomic_registry,
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "development".to_string(),
            project_root: project_root.clone(),
            aether_root: project_root.clone(),
            is_ready: is_ready.clone(),
            active_sse_clients: active_sse_clients.clone(),
            connected_clients: connected_clients.clone(),
            next_sse_counter: next_sse_counter.clone(),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };

        let app = handlers::build_router(state.clone());

        // 1. Fresh state returns 0 connected clients
        let req = Request::builder()
            .uri("/_aether/api/dev/clients")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let token = crate::state::dev_pairing_token(&state).expect("a dev server has a token");
        assert_eq!(resp.headers().get("x-aether-token").and_then(|v| v.to_str().ok()), Some(token));
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["pairing_token"].as_str(), Some(token));
        let prod =
            handlers::build_router(ServerState { mode: "production".to_string(), ..state.clone() });
        for (method, uri) in [
            ("GET", "/_aether/api/dev/clients"),
            ("GET", "/_aether/api/dev/status"),
            ("GET", "/_aether/api/dev/heartbeat?client_id=x"),
            ("POST", "/_aether/api/dev/disconnect?client_id=x"),
            ("GET", "/_aether/api/dev/logs"),
            ("POST", "/_aether/api/dev/logs"),
            ("GET", "/_aether/api/dev/logs/stream"),
            ("POST", "/log-browser-error"),
        ] {
            let req =
                Request::builder().method(method).uri(uri).body(axum::body::Body::empty()).unwrap();
            let resp = prod.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "expected 404 for {method} {uri}");
        }
        let mut opted_in_cfg = state.config.clone();
        opted_in_cfg.server.enable_dev_endpoints = true;
        let prod_opted_in = handlers::build_router(ServerState {
            mode: "production".to_string(),
            config: opted_in_cfg,
            ..state.clone()
        });
        let req = Request::builder()
            .uri("/_aether/api/dev/clients")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = prod_opted_in.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get("x-aether-token").is_none());
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(json.get("pairing_token").is_none(), "{json}");

        let auth = crate::auth::StaticCredentialsAuthenticator::new()
            .with_bearer_token("tok_ops", crate::auth::Principal::new("ops", "Ops"));
        let mut authed_cfg = state.config.clone();
        authed_cfg.server.enable_dev_endpoints = true;
        let prod_authed = handlers::build_router(ServerState {
            mode: "production".to_string(),
            config: authed_cfg,
            authenticator: Some(Arc::new(auth)),
            ..state.clone()
        });
        let unauth_resp = prod_authed
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/dev/clients")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);
        let auth_resp = prod_authed
            .oneshot(
                Request::builder()
                    .uri("/_aether/api/dev/clients")
                    .header(axum::http::header::AUTHORIZATION, "Bearer tok_ops")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(auth_resp.status(), StatusCode::OK);

        // 2. Verify device name resolution heuristics
        assert_eq!(
            handlers::subscribe::resolve_device_name(Some("Pixel 9 Pro"), None, "android"),
            "Pixel 9 Pro"
        );
        assert_eq!(
            handlers::subscribe::resolve_device_name(
                None,
                Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36"),
                "web"
            ),
            "Chrome (macOS)"
        );
        assert_eq!(
            handlers::subscribe::resolve_device_name(
                None,
                Some("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)"),
                "ios"
            ),
            "iPhone"
        );

        // 3. Register a polling client via heartbeat
        let hb_req = Request::builder()
            .uri("/_aether/api/dev/heartbeat?client_id=studio_tab_1&platform=studio&device=Aether+Studio&route=/index")
            .body(axum::body::Body::empty())
            .unwrap();
        let hb_resp = app.clone().oneshot(hb_req).await.unwrap();
        assert_eq!(hb_resp.status(), StatusCode::OK);

        // 4. Verify dev clients endpoint reflects the registered client
        let req_after = Request::builder()
            .uri("/_aether/api/dev/clients")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_after = app.clone().oneshot(req_after).await.unwrap();
        assert_eq!(resp_after.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(resp_after.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(json["total_clients"], 1);
        assert_eq!(json["summary"]["studio"], 1);
        assert_eq!(json["clients"][0]["id"], "studio_tab_1");
        assert_eq!(json["clients"][0]["transport"], "polling");
        assert_eq!(json["clients"][0]["device_name"], "Aether Studio");

        // 5. Test explicit disconnect removes the client immediately
        let dc_req = Request::builder()
            .uri("/_aether/api/dev/disconnect?client_id=studio_tab_1")
            .body(axum::body::Body::empty())
            .unwrap();
        let dc_resp = app.clone().oneshot(dc_req).await.unwrap();
        assert_eq!(dc_resp.status(), StatusCode::OK);

        let req_after_dc = Request::builder()
            .uri("/_aether/api/dev/clients")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_after_dc = app.clone().oneshot(req_after_dc).await.unwrap();
        let body_bytes_dc =
            axum::body::to_bytes(resp_after_dc.into_body(), usize::MAX).await.unwrap();
        let json_dc: serde_json::Value = serde_json::from_slice(&body_bytes_dc).unwrap();
        assert_eq!(json_dc["total_clients"], 0);

        // 6. Test automatic lease expiration pruning
        handlers::touch_polling_client(
            &state,
            "expired_tab".to_string(),
            "studio".to_string(),
            "Old Studio".to_string(),
            "127.0.0.1".to_string(),
            "/".to_string(),
            "v2".to_string(),
            "development".to_string(),
        );
        if let Ok(mut map) = state.connected_clients.write() {
            if let Some(c) = map.get_mut("expired_tab") {
                c.last_seen_at = c.last_seen_at.saturating_sub(10);
            }
        }
        let req_prune = Request::builder()
            .uri("/_aether/api/dev/clients")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_prune = app.clone().oneshot(req_prune).await.unwrap();
        let body_bytes_prune =
            axum::body::to_bytes(resp_prune.into_body(), usize::MAX).await.unwrap();
        let json_prune: serde_json::Value = serde_json::from_slice(&body_bytes_prune).unwrap();
        assert_eq!(json_prune["total_clients"], 0);
    }

    #[tokio::test]
    async fn test_runtime_logs_api_and_buffering() {
        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let project_root = resolve_project_root();
        let config = ServerConfig::default();
        let resolver = Arc::new(HostResolver::new());
        let atomic_registry = Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        )));

        let state = ServerState {
            resolver: resolver.clone(),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: config.clone(),
            atomic_registry,
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "development".to_string(),
            project_root: project_root.clone(),
            aether_root: project_root.clone(),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };

        let app = handlers::build_router(state.clone());

        let log_payload = serde_json::json!({
            "level": "ERROR",
            "tag": "WebRuntime",
            "source": "web:chrome",
            "message": "Uncaught TypeError: Cannot read properties of undefined",
            "file": "src/screens/Feed.tsx",
            "lineno": 48,
            "colno": 22,
            "stack": "Error at Feed (src/screens/Feed.tsx:48:22)"
        });
        let req_post = Request::builder()
            .method("POST")
            .uri("/_aether/api/dev/logs")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(serde_json::to_vec(&log_payload).unwrap()))
            .unwrap();
        let resp_post = app.clone().oneshot(req_post).await.unwrap();
        assert_eq!(resp_post.status(), StatusCode::OK);

        let req_get = Request::builder()
            .uri("/_aether/api/dev/logs?level=error")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_get = app.clone().oneshot(req_get).await.unwrap();
        assert_eq!(resp_get.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp_get.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["count"], 1);
        assert_eq!(json["logs"][0]["tag"], "WebRuntime");
        assert_eq!(json["logs"][0]["location"]["line"], 48);

        let req_ai = Request::builder()
            .uri("/_aether/api/dev/logs?format=ai")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_ai = app.clone().oneshot(req_ai).await.unwrap();
        assert_eq!(resp_ai.status(), StatusCode::OK);
        let bytes_ai = axum::body::to_bytes(resp_ai.into_body(), usize::MAX).await.unwrap();
        let prompt_text = String::from_utf8_lossy(&bytes_ai);
        assert!(prompt_text.contains("Root Cause Candidate"));
        assert!(prompt_text.contains("Feed.tsx"));

        let req_clear = Request::builder()
            .method("POST")
            .uri("/_aether/api/dev/logs/clear")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_clear = app.clone().oneshot(req_clear).await.unwrap();
        assert_eq!(resp_clear.status(), StatusCode::OK);

        let req_verify = Request::builder()
            .uri("/_aether/api/dev/logs")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_verify = app.clone().oneshot(req_verify).await.unwrap();
        let bytes_verify = axum::body::to_bytes(resp_verify.into_body(), usize::MAX).await.unwrap();
        let json_verify: serde_json::Value = serde_json::from_slice(&bytes_verify).unwrap();
        assert_eq!(json_verify["count"], 0);
    }

    #[tokio::test]
    async fn test_server_builder_and_layout_provider_html_and_pb() {
        let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
        #[cfg(not(feature = "bazel"))]
        use aether_web_ssr::ProtoSerialize as _;
        #[cfg(feature = "bazel")]
        use protobuf::Serialize as _;

        let tmp = std::env::temp_dir().join(format!(
            "aether_server_lib_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(
            tmp.join("aether_app_config.json"),
            r#"{"app":{"name":"ProviderApp","version":"1.0.0"},"sandbox":{"allowed_rpc":["/api/a2ui"]}}"#,
        )
        .unwrap();

        std::fs::write(
            tmp.join("src/fallback_route.a2ui.json"),
            r#"[
                {"version":"v1.0","createSurface":{"surfaceId":"main","catalogId":"standard"}},
                {"version":"v1.0","updateComponents":{"surfaceId":"main","components":[
                    {"id":"root","component":"Text","text":"Fallback Static Route"}
                ]}}
            ]"#,
        )
        .unwrap();

        let prev_cfg = crate::config::get_cached_app_config();
        let server = Server::builder(&tmp)
            .mode(Mode::Development)
            .layout_provider(|route: &str, req: &RequestParts| {
                if route != "/restaurants" {
                    return None;
                }
                let session = req.cookie("sid").unwrap_or("anon");
                let a2ui = format!(
                    r#"[
                        {{"version":"v1.0","createSurface":{{"surfaceId":"main","catalogId":"standard"}}}},
                        {{"version":"v1.0","updateDataModel":{{"surfaceId":"main","path":"/user","value":"{session}"}}}},
                        {{"version":"v1.0","updateComponents":{{"surfaceId":"main","components":[
                            {{"id":"root","component":"Text","text":"Session: {session}"}}
                        ]}}}}
                    ]"#
                );
                let mut sink = aether_common::DiagnosticSink::new();
                let screen = aether_a2ui_compiler::compile(
                    &a2ui,
                    &aether_a2ui_compiler::CompileOptions {
                        file: "restaurants.a2ui.json",
                        route: "/restaurants",
                        action_url: Some("/api/a2ui"),
                        ..aether_a2ui_compiler::CompileOptions::default()
                    },
                    &mut sink,
                )?;
                let bytes = screen.serialize().ok()?.to_vec();
                Some(ProvidedLayout::new(bytes, format!("k_{session}")))
            })
            .build()
            .expect("Server::builder should succeed");

        // 1. HTML SSR via LayoutProvider with session cookie
        let req_html = Request::builder()
            .uri("/restaurants")
            .header("cookie", "sid=alice")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_html = server.handle(req_html).await.unwrap();
        assert_eq!(resp_html.status(), StatusCode::OK);
        let html_bytes = axum::body::to_bytes(resp_html.into_body(), usize::MAX).await.unwrap();
        let html_str = String::from_utf8_lossy(&html_bytes);
        assert!(html_str.contains("Session: alice"), "expected provider HTML: {html_str}");

        // 2. Protobuf negotiation (.pb) via LayoutProvider with different session cookie
        let req_pb = Request::builder()
            .uri("/restaurants.pb")
            .header("cookie", "sid=bob")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp_pb = server.handle(req_pb).await.unwrap();
        assert_eq!(resp_pb.status(), StatusCode::OK);
        let pb_bytes = axum::body::to_bytes(resp_pb.into_body(), usize::MAX).await.unwrap();
        let layout_resp =
            layout_rust_proto::LayoutResponse::parse(&pb_bytes).expect("valid LayoutResponse");
        assert!(!layout_resp.visual_tree().is_empty());
        let pb_screen = layout_rust_proto::UIScreen::parse(layout_resp.visual_tree())
            .expect("valid UIScreen in visual_tree");
        let user_val = pb_screen
            .initial_state()
            .get("sandbox.a2ui.main.user")
            .expect("expected sandbox.a2ui.main.user in UIScreen.initial_state");
        assert_eq!(user_val.string_value(), "bob");

        // 3. Fallback to on-disk route when LayoutProvider returns None
        let req_fallback =
            Request::builder().uri("/fallback_route").body(axum::body::Body::empty()).unwrap();
        let resp_fallback = server.handle(req_fallback).await.unwrap();
        assert_eq!(resp_fallback.status(), StatusCode::OK);
        let fb_bytes = axum::body::to_bytes(resp_fallback.into_body(), usize::MAX).await.unwrap();
        let fb_str = String::from_utf8_lossy(&fb_bytes);
        assert!(fb_str.contains("Fallback Static Route"), "expected fallback HTML: {fb_str}");

        if let Ok(mut guard) = crate::config::APP_CONFIG_CACHE.write() {
            *guard = Some(prev_cfg);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
