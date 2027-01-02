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

use aether_server_lib::aether_host_resolver::HostResolver;
use aether_server_lib::aether_web_ssr;
use aether_server_lib::config::{resolve_project_root, ServerConfig};
use aether_server_lib::layout_rust_proto;
#[cfg(feature = "bazel")]
use aether_server_lib::protobuf::Parse as _;
use aether_server_lib::state::ServerState;
use aether_server_lib::{
    auth, compression, config, dynamic_state, file_watcher, handlers, jit, logger, runtime_logs,
};
#[cfg(not(feature = "bazel"))]
use aether_web_ssr::ProtoParse as _;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoConnBuilder;
use hyper_util::service::TowerToHyperService;
use std::collections::HashMap;
use std::pin::pin;
use std::sync::{Arc, RwLock};

#[tokio::main]
async fn main() {
    logger::init_async_logger();
    let project_root = resolve_project_root();
    std::env::set_var("AETHER_ROOT", &project_root);

    let (app_config_path, _base_dir) = config::resolve_app_config_path_raw(&project_root);
    let (config, config_desc) = if app_config_path.exists() {
        let config_content = std::fs::read_to_string(&app_config_path).unwrap_or_else(|e| {
            panic!("❌ [Server Fatal Error] Failed to read {}: {}", app_config_path.display(), e)
        });
        let cfg: ServerConfig = serde_json::from_str(&config_content).unwrap_or_else(|e| {
            panic!("❌ [Server Fatal Error] Failed to parse {}: {}", app_config_path.display(), e)
        });
        (cfg, format!("master configuration from {}", app_config_path.display()))
    } else {
        (ServerConfig::default(), "default embedded configuration".to_string())
    };
    println!("⚙️ [Server] Loaded {}", config_desc);

    let global_styles = config::get_custom_stylesheets();
    println!(
        "🎨 [Server] Loaded {} global custom stylesheets: {:?}",
        global_styles.len(),
        global_styles
    );

    let app_config = config::get_cached_app_config();
    let app_framework = jit::web::get_app_framework();
    println!(
        "📱 [Server] Resolved SDUI Application Manifest: {} (framework: {})",
        app_config.app_config_path.display(),
        app_framework
    );

    let default_route_file = config
        .routing
        .default_landing_path
        .split("file=")
        .nth(1)
        .unwrap_or("")
        .trim_start_matches('/')
        .to_string();
    if !default_route_file.is_empty() {
        let target_file_path = project_root.join(&config.routing.src_dir).join(&default_route_file);
        if !target_file_path.exists() {
            eprintln!(
                "⚠️  [Server Warning] Configured default landing path file '{}' was not found on disk at '{}'!",
                default_route_file,
                target_file_path.display()
            );
        }
    }

    let resolver = Arc::new(HostResolver::new());

    let args: Vec<String> = std::env::args().collect();
    let mode = args
        .iter()
        .position(|r| r == "--mode")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| "development".to_string());

    logger::set_logging_enabled(mode == "development" || mode == "debug" || cfg!(debug_assertions));

    match auth::config::validate_app_config(&config::get_cached_app_config(), &mode) {
        Ok(Some(kind)) => println!("🔐 [server.auth] {kind} verifier configured"),
        Ok(None) => {}
        Err(errors) => {
            eprintln!(
                "❌ [server.auth] invalid configuration in aether_app_config.json:\n  - {}",
                errors.join("\n  - ")
            );
            std::process::exit(1);
        }
    }

    let host = args
        .iter()
        .position(|r| r == "--host")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| config.server.host.clone());

    let port: u16 = args
        .iter()
        .position(|r| r == "--port")
        .and_then(|i| args.get(i + 1).and_then(|p| p.parse().ok()))
        .unwrap_or(config.server.port);

    let daemon_host = args
        .iter()
        .position(|r| r == "--daemon-host")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| config.compiler_daemon.host.clone());

    let daemon_port: u16 = std::env::var("AETHER_DAEMON_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .or_else(|| {
            args.iter()
                .position(|r| r == "--daemon-port")
                .and_then(|i| args.get(i + 1).and_then(|p| p.parse().ok()))
        })
        .unwrap_or(config.compiler_daemon.port);

    let mut config = config;
    config.server.host = host.clone();
    config.server.port = port;
    config.compiler_daemon.host = daemon_host;
    config.compiler_daemon.port = daemon_port;
    config.routing.dist_dir = config::server_paths().dist_dir.to_string_lossy().to_string();

    if args.iter().any(|a| a == "--tls") {
        config.server.tls.enabled = true;
    } else if args.iter().any(|a| a == "--no-tls") {
        config.server.tls.enabled = false;
    }

    if let Some(tls_p) = args
        .iter()
        .position(|r| r == "--tls-port")
        .and_then(|i| args.get(i + 1).and_then(|p| p.parse().ok()))
    {
        config.server.tls.port = tls_p;
    }

    if let Some(cert) =
        args.iter().position(|r| r == "--cert-file").and_then(|i| args.get(i + 1).cloned())
    {
        config.server.tls.cert_file = Some(cert);
    }
    if let Some(key) =
        args.iter().position(|r| r == "--key-file").and_then(|i| args.get(i + 1).cloned())
    {
        config.server.tls.key_file = Some(key);
    }

    println!("=======================================================================");
    println!("🚀 Starting Aether Server");
    println!("   - Mode: {}", mode);
    println!("   - Host: {}", host);
    println!("   - Port: {}", port);
    println!("   - Distribution Dir: {}", config.routing.dist_dir);
    let default_landing = if !config.routing.default_landing_path.is_empty() {
        config.routing.default_landing_path.as_str()
    } else if !default_route_file.is_empty() {
        default_route_file.as_str()
    } else {
        "/"
    };
    println!("   - Default Landing Path: {}", default_landing);
    println!("   - Kotlin Compiler: In-Process Rust (aether_compose_compiler)");
    if config.server.tls.enabled {
        println!("   - TLS (HTTPS): Enabled (Port: {})", config.server.tls.port);
        if let Some(cert) = config.server.tls.resolve_cert_path(&project_root) {
            println!("     • Certificate: {}", cert.display());
        }
        if let Some(key) = config.server.tls.resolve_key_path(&project_root) {
            println!("     • Private Key: {}", key.display());
        }
    } else {
        println!("   - TLS (HTTPS): Disabled (Cleartext HTTP / Edge Proxy Mode)");
    }
    println!("=======================================================================");

    jit::web::reload_native_views_cache();
    dynamic_state::preload_mock_data(&project_root, &config.routing.src_dir);
    let _dist_dir_path = project_root.join(&config.routing.dist_dir);

    let manifest_path = if std::path::Path::new(&config.routing.dist_dir).is_absolute() {
        std::path::PathBuf::from(&config.routing.dist_dir).join("image_metadata.json")
    } else {
        project_root.join(&config.routing.dist_dir).join("image_metadata.json")
    };
    if manifest_path.exists() {
        match aether_web_ssr::load_image_metadata_manifest_with_root(
            &manifest_path,
            Some(&project_root),
        ) {
            Ok(count) => {
                println!(
                    "🖼️  [Image Cache] Pre-warmed {} image metadata entries from {}",
                    count,
                    manifest_path.display()
                );
            }
            Err(e) => {
                eprintln!(
                    "⚠️  [Image Cache Warning] Failed to load {}: {}",
                    manifest_path.display(),
                    e
                );
            }
        }
    }

    let (hot_reload_tx, _) = tokio::sync::broadcast::channel::<String>(256);

    let comp_mode = if mode == "development" {
        aether_web_ssr::CompilationMode::Development
    } else {
        aether_web_ssr::CompilationMode::Production
    };
    let atomic_registry = {
        let dist_styles_dir = project_root.join(&config.routing.dist_dir).join("_aether/styles");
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

    let is_ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let active_sse_clients = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let connected_clients = Arc::new(RwLock::new(HashMap::new()));
    let next_sse_counter = Arc::new(std::sync::atomic::AtomicU64::new(1));

    let dist_dir_path = if std::path::Path::new(&config.routing.dist_dir).is_absolute() {
        std::path::PathBuf::from(&config.routing.dist_dir)
    } else {
        project_root.join(&config.routing.dist_dir)
    };
    let compression_dict = compression::load_compression_dictionary(
        &project_root,
        &dist_dir_path,
        config.compression_dictionary_path(),
    )
    .map(Arc::new);
    if let Some(ref dict) = compression_dict {
        println!(
            "🗜️  [Compression] Loaded shared Brotli dictionary '{}' (size: {} bytes, url: {}, sha256: {})",
            dict.name,
            dict.bytes.len(),
            dict.url_path,
            dict.sha256_hex
        );
    }

    let log_file_path = project_root.join("scratch/runtime.log");
    let log_buffer = Arc::new(runtime_logs::LogBuffer::new(2000, Some(log_file_path)));

    let state = ServerState {
        resolver: resolver.clone(),
        hot_reload_tx: Some(hot_reload_tx.clone()),
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: config.clone(),
        atomic_registry: atomic_registry.clone(),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        runtime_cache: Arc::new(RwLock::new(None)),
        mode,
        project_root: project_root.clone(),
        aether_root: project_root.clone(),
        is_ready: is_ready.clone(),
        active_sse_clients: active_sse_clients.clone(),
        connected_clients: connected_clients.clone(),
        next_sse_counter: next_sse_counter.clone(),
        compression_dict,
        log_buffer,
        authenticator: None,
        layout_provider: None,
        push_token_store: Arc::new(aether_server_lib::push::InMemoryPushTokenStore::new()),
        sse_subscribe_tokens: Arc::new(aether_server_lib::state::SseSubscribeTokenStore::new()),
    };

    // Every app ships its own web runtime; without it the server refuses to
    // serve the app rather than guess one.
    if let Err(err) =
        jit::web::init_runtime_cache(&project_root, &config.routing.dist_dir, &state.runtime_cache)
    {
        eprintln!("{}", err);
        std::process::exit(1);
    }

    if let Err(err) = jit::engine::init_styles_cache(&project_root, &config.routing.dist_dir) {
        eprintln!("{}", err);
        if state.mode != "development" {
            panic!("{}", err);
        }
    }

    jit::preload_all_layouts(&state);

    let mut _backend_child = if state.mode == "development" {
        file_watcher::eager_sync_src_to_dist(
            &project_root,
            &config.routing.dist_dir,
            &config.routing.src_dir,
        );
        let src_dir = project_root.join(&config.routing.src_dir);
        if src_dir.exists() {
            println!("👀 [File Watcher] Initializing hybrid watcher on '{}'...", src_dir.display());
            file_watcher::spawn_file_watcher(
                src_dir,
                project_root.clone(),
                config.routing.dist_dir.clone(),
                config.routing.src_dir.clone(),
                state.runtime_cache.clone(),
                Some(hot_reload_tx.clone()),
                state.change_version.clone(),
                state.recent_changes.clone(),
                state.file_cache.clone(),
                state.atomic_registry.clone(),
                state.resolver.clone(),
                state.mode.clone(),
            );
        }
        aether_server_lib::backend_proxy::spawn_backend_process(
            &config.server.backend,
            &project_root,
        )
    } else {
        None
    };

    let app = handlers::build_router(state);

    let bind_addr = format!("{}:{}", host, port);
    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "❌ [Server Fatal Error] Failed to bind server to {}: {}. \
                 The address/port is already in use by another process. \
                 Please stop the conflicting process or specify a different port with --port.",
                bind_addr, e
            );
            std::process::exit(1);
        }
    };

    is_ready.store(true, std::sync::atomic::Ordering::SeqCst);

    let pid_path = project_root.join(&config.server.pid_file);
    let pid = std::process::id();
    if let Err(e) = std::fs::write(&pid_path, pid.to_string()) {
        eprintln!("⚠️  [Server] Failed to write PID file {}: {}", pid_path.display(), e);
    } else {
        println!("📌 [Server] Recorded process PID {} to {}", pid, pid_path.display());
    }

    let pid_path_cleanup = pid_path.clone();
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let shutdown_is_ready = is_ready.clone();
    let shutdown_hot_reload_tx = hot_reload_tx.clone();
    let shutdown_lb_grace = config.server.shutdown_lb_grace_secs;
    let shutdown_drain_timeout = config.server.shutdown_drain_timeout_secs;

    tokio::spawn(async move {
        #[cfg(unix)]
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();

        #[cfg(unix)]
        let sig_name = tokio::select! {
            _ = tokio::signal::ctrl_c() => "SIGINT (Ctrl+C)",
            _ = async {
                if let Some(ref mut sig) = sigterm {
                    sig.recv().await
                } else {
                    std::future::pending().await
                }
            } => "SIGTERM",
        };

        #[cfg(not(unix))]
        let sig_name = {
            let _ = tokio::signal::ctrl_c().await;
            "SIGINT (Ctrl+C)"
        };

        println!("\n🛑 [Server] Graceful shutdown signal received ({})", sig_name);
        println!("   1. Transitioning /readyz probe to 503 (stopping load-balancer traffic)...");
        shutdown_is_ready.store(false, std::sync::atomic::Ordering::SeqCst);

        if shutdown_lb_grace > 0 {
            println!(
                "   2. Waiting {}s for upstream load-balancer route propagation...",
                shutdown_lb_grace
            );
            tokio::time::sleep(tokio::time::Duration::from_secs(shutdown_lb_grace)).await;
        }

        println!("   3. Emitting 'event: reconnect' to active SSE stream clients...");
        let _ = shutdown_hot_reload_tx.send(
            serde_json::json!({
                "event": "reconnect",
                "retry_after_ms": 1000
            })
            .to_string(),
        );

        println!(
            "   4. Initiating drain of active connections (up to {}s)...",
            shutdown_drain_timeout
        );
        let _ = shutdown_tx.send(true);

        let _ = std::fs::remove_file(&pid_path_cleanup);
    });

    println!(
        "⚡ [Server] HTTP/1.1 and HTTP/2 Cleartext (h2c) auto-negotiation active on {}",
        bind_addr
    );

    let mut auto_builder = AutoConnBuilder::new(TokioExecutor::new());
    auto_builder.http2().enable_connect_protocol();

    loop {
        let (tcp_stream, _remote_addr) = tokio::select! {
            res = listener.accept() => {
                match res {
                    Ok(conn) => conn,
                    Err(e) => {
                        eprintln!("⚠️  [Server] TCP accept error: {}", e);
                        continue;
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
        };

        let _ = tcp_stream.set_nodelay(true);

        let tower_service = app.clone();
        let auto_builder = auto_builder.clone();
        let mut conn_shutdown_rx = shutdown_rx.clone();

        tokio::spawn(async move {
            let io = TokioIo::new(tcp_stream);
            let hyper_service = TowerToHyperService::new(tower_service);
            let mut conn = pin!(auto_builder.serve_connection_with_upgrades(io, hyper_service));

            tokio::select! {
                result = conn.as_mut() => {
                    if let Err(_err) = result {
                        // Connection closed or client disconnected
                    }
                }
                _ = conn_shutdown_rx.changed() => {
                    if *conn_shutdown_rx.borrow() {
                        conn.as_mut().graceful_shutdown();
                    }
                }
            }
        });
    }
}
