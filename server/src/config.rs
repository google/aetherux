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

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn resolve_bazel_workspace_root(start_path: &Path) -> Option<PathBuf> {
    if let Some(ws) = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .or_else(|| std::env::var_os("BUILD_WORKING_DIRECTORY"))
    {
        let p = PathBuf::from(ws);
        if p.exists() {
            return Some(p);
        }
    }
    let mut path = start_path.to_path_buf();
    while !path.join("WORKSPACE").exists() {
        if let Some(parent) = path.parent() {
            path = parent.to_path_buf();
        } else {
            return None;
        }
    }
    Some(path)
}

pub fn resolve_workspace_root(start_path: &Path) -> PathBuf {
    if let Some(ws) = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .or_else(|| std::env::var_os("BUILD_WORKING_DIRECTORY"))
    {
        let p = PathBuf::from(ws);
        if p.exists() {
            return p;
        }
    }
    let mut path = start_path.to_path_buf();
    while !path.join("WORKSPACE").exists()
        && !path.join("Cargo.toml").exists()
        && !path.join(".git").exists()
    {
        if let Some(parent) = path.parent() {
            path = parent.to_path_buf();
        } else {
            return start_path.to_path_buf();
        }
    }
    path
}

static PROJECT_ROOT_CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn resolve_project_root() -> PathBuf {
    PROJECT_ROOT_CACHE
        .get_or_init(|| {
            let raw_path = resolve_project_root_raw();
            std::fs::canonicalize(&raw_path).unwrap_or(raw_path)
        })
        .clone()
}

fn resolve_project_root_raw() -> PathBuf {
    let bwd = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .or_else(|| std::env::var_os("BUILD_WORKING_DIRECTORY"))
        .map(PathBuf::from);

    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if args[i] == "--project-root" && i + 1 < args.len() {
            let path = PathBuf::from(&args[i + 1]);
            if path.is_absolute() && path.exists() {
                println!(
                    "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                    path.display()
                );
                return path;
            }
            if let Some(ref bwd_path) = bwd {
                let wp = bwd_path.join(&path);
                if wp.exists() {
                    println!(
                        "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                        wp.display()
                    );
                    return wp;
                }
            }
            if path.exists() {
                println!(
                    "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                    path.display()
                );
                return path;
            }
        } else if args[i].starts_with("--project-root=") {
            let path = PathBuf::from(args[i].replace("--project-root=", ""));
            if path.is_absolute() && path.exists() {
                println!(
                    "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                    path.display()
                );
                return path;
            }
            if let Some(ref bwd_path) = bwd {
                let wp = bwd_path.join(&path);
                if wp.exists() {
                    println!(
                        "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                        wp.display()
                    );
                    return wp;
                }
            }
            if path.exists() {
                println!(
                    "📡 [Server] Resolved project root from --project-root CLI flag: {}",
                    path.display()
                );
                return path;
            }
        }
    }

    if let Ok(env_root) = std::env::var("AETHER_ROOT") {
        let path = PathBuf::from(env_root);
        if path.exists() {
            return path;
        }
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd
}

fn default_prefetch() -> String {
    "hover".to_string()
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct ServerTlsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_tls_port")]
    pub port: u16,
    #[serde(default, alias = "cert")]
    pub cert_file: Option<String>,
    #[serde(default, alias = "key")]
    pub key_file: Option<String>,
}

fn default_tls_port() -> u16 {
    8443
}

impl ServerTlsConfig {
    pub fn resolve_cert_path(&self, project_root: &Path) -> Option<PathBuf> {
        self.cert_file.as_ref().map(|f| {
            let p = PathBuf::from(f);
            if p.is_absolute() {
                p
            } else {
                project_root.join(p)
            }
        })
    }

    pub fn resolve_key_path(&self, project_root: &Path) -> Option<PathBuf> {
        self.key_file.as_ref().map(|f| {
            let p = PathBuf::from(f);
            if p.is_absolute() {
                p
            } else {
                project_root.join(p)
            }
        })
    }
}

#[derive(Deserialize, Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerBackendConfig {
    /// Upstream backend origin (e.g. `"http://127.0.0.1:8090"`) that the
    /// development server proxies matching action requests to.
    #[serde(default)]
    pub url: String,
    /// Optional command started and stopped by the development server when
    /// running in `development` mode.
    #[serde(default)]
    pub command: Option<String>,
    /// Explicit route patterns (e.g. `["/api/*"]`) proxied to `url` in
    /// addition to entries discovered from `dist/_aether/endpoints.json`.
    #[serde(default)]
    pub routes: Vec<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ServerNodeConfig {
    #[serde(default = "default_server_host")]
    pub host: String,
    #[serde(default = "default_server_port")]
    pub port: u16,
    #[serde(default = "default_pid_file")]
    pub pid_file: String,
    /// The shared Brotli dictionary (`/_aether/dict/aether_v1.dict`): off
    /// unless the app config turns it on.
    #[serde(default)]
    pub compression_dictionary: bool,
    #[serde(default = "default_max_body_size_render")]
    pub max_body_size_render_bytes: usize,
    #[serde(default = "default_max_body_size_publish")]
    pub max_body_size_publish_bytes: usize,
    #[serde(default = "default_max_decompressed_bytes")]
    pub max_decompressed_bytes: usize,
    #[serde(default = "default_max_sse_clients")]
    pub max_sse_clients: usize,
    #[serde(default = "default_sse_channel_capacity")]
    pub sse_channel_capacity: usize,
    #[serde(default = "default_sse_heartbeat_secs")]
    pub sse_heartbeat_secs: u64,
    #[serde(default = "default_shutdown_drain_timeout_secs")]
    pub shutdown_drain_timeout_secs: u64,
    #[serde(default = "default_shutdown_lb_grace_secs")]
    pub shutdown_lb_grace_secs: u64,
    #[serde(default = "default_max_layout_eval_timeout_ms")]
    pub max_layout_eval_timeout_ms: u64,
    #[serde(default = "default_enable_security_headers")]
    pub enable_security_headers: bool,
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default)]
    pub tls: ServerTlsConfig,
    /// Opt-in flag allowing `/_aether/api/dev/clients`, `/_aether/api/dev/status`,
    /// `/_aether/api/dev/heartbeat`, `/_aether/api/dev/disconnect`, `/_aether/api/dev/logs*`,
    /// and `/log-browser-error` in production (subject to `server.auth` when configured).
    #[serde(default)]
    pub enable_dev_endpoints: bool,
    /// Optional explicit canonical origin (e.g. `https://app.example.com`) used by
    /// `/sitemap.xml` and `/robots.txt` instead of request `Host` / `X-Forwarded-Proto`.
    #[serde(default)]
    pub public_origin: Option<String>,
    /// Optional secret token required via `X-Aether-Publish-Token` or
    /// `Authorization: Bearer <token>` to authorize `POST /_aether/api/v1/publish` in
    /// production. When `None`, HTTP publish is disabled outside development mode while
    /// in-process `Server::publish` and FFI publishing remain active.
    #[serde(default)]
    pub publish_token: Option<String>,
    /// Server-side request authentication (`server.auth`, see
    /// [`crate::auth::config`]). Kept raw and validated when the server builds
    /// its authenticator; never shipped to clients.
    #[serde(default)]
    pub auth: Option<serde_json::Value>,
    /// Optional app-owned backend configuration (`server.backend`) for
    /// development proxying and child-process management.
    #[serde(default)]
    pub backend: ServerBackendConfig,
}

impl Default for ServerNodeConfig {
    fn default() -> Self {
        Self {
            host: default_server_host(),
            port: default_server_port(),
            pid_file: default_pid_file(),
            compression_dictionary: false,
            max_body_size_render_bytes: default_max_body_size_render(),
            max_body_size_publish_bytes: default_max_body_size_publish(),
            max_decompressed_bytes: default_max_decompressed_bytes(),
            max_sse_clients: default_max_sse_clients(),
            sse_channel_capacity: default_sse_channel_capacity(),
            sse_heartbeat_secs: default_sse_heartbeat_secs(),
            shutdown_drain_timeout_secs: default_shutdown_drain_timeout_secs(),
            shutdown_lb_grace_secs: default_shutdown_lb_grace_secs(),
            max_layout_eval_timeout_ms: default_max_layout_eval_timeout_ms(),
            enable_security_headers: default_enable_security_headers(),
            allowed_origins: Vec::new(),
            tls: ServerTlsConfig::default(),
            enable_dev_endpoints: false,
            public_origin: None,
            publish_token: None,
            auth: None,
            backend: ServerBackendConfig::default(),
        }
    }
}

fn default_server_host() -> String {
    "0.0.0.0".to_string()
}
fn default_server_port() -> u16 {
    8080
}
fn default_pid_file() -> String {
    ".aether.pid".to_string()
}
fn default_max_body_size_render() -> usize {
    4 * 1024 * 1024 // 4MB
}
fn default_max_body_size_publish() -> usize {
    10 * 1024 * 1024 // 10MB
}
fn default_max_decompressed_bytes() -> usize {
    16 * 1024 * 1024 // 16MB
}
fn default_max_sse_clients() -> usize {
    20_000
}
fn default_sse_channel_capacity() -> usize {
    64
}
fn default_sse_heartbeat_secs() -> u64 {
    15
}
fn default_shutdown_drain_timeout_secs() -> u64 {
    25
}
fn default_shutdown_lb_grace_secs() -> u64 {
    5
}
fn default_max_layout_eval_timeout_ms() -> u64 {
    50
}
fn default_enable_security_headers() -> bool {
    true
}

#[derive(Deserialize, Debug, Clone)]
pub struct CompilerDaemonConfig {
    #[serde(default = "default_daemon_host")]
    pub host: String,
    #[serde(default = "default_daemon_port")]
    pub port: u16,
}

impl Default for CompilerDaemonConfig {
    fn default() -> Self {
        Self { host: default_daemon_host(), port: default_daemon_port() }
    }
}

impl CompilerDaemonConfig {
    pub fn daemon_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

fn default_daemon_host() -> String {
    "127.0.0.1".to_string()
}
fn default_daemon_port() -> u16 {
    9090
}

#[derive(Deserialize, Debug, Clone)]
pub struct KotlinCompilerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_daemon_host")]
    pub host: String,
    #[serde(default = "default_daemon_port")]
    pub port: u16,
}

impl Default for KotlinCompilerConfig {
    fn default() -> Self {
        Self { enabled: false, host: default_daemon_host(), port: default_daemon_port() }
    }
}

impl KotlinCompilerConfig {
    pub fn daemon_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

pub use aether_web_ssr::CompilerProfile;

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum ScriptingSetting {
    Boolean(bool),
    String(String),
}

impl Default for ScriptingSetting {
    fn default() -> Self {
        ScriptingSetting::Boolean(true)
    }
}

impl ScriptingSetting {
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Boolean(b) => *b,
            Self::String(s) => match s.trim().to_lowercase().as_str() {
                "disabled" | "false" | "off" | "no" => false,
                _ => true,
            },
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone, Default)]
pub struct AppCompilerConfig {
    #[serde(default)]
    pub enable_production_jit: bool,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub audit: Option<bool>,
    #[serde(default)]
    pub audit_viewports: Option<String>,
    /// Modules whose components every route may use without importing them
    /// (`aether_compiler::CompileOptions::component_libraries`), written from
    /// the source root: `./components/ui`, `@/components/ui`.
    #[serde(default, alias = "componentLibraries")]
    pub component_libraries: Vec<String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct AppSandboxConfig {
    #[serde(default)]
    pub trusted_routes: Vec<String>,
    #[serde(default, alias = "allowed_rpcs")]
    pub allowed_rpc: Vec<String>,
    /// `sandbox.trusted_embeds` (`{ server, uris }` rules), kept raw and
    /// validated with `mcp` ([`AppConfig::mcp_config`]) so a malformed rule
    /// never discards the rest of the config.
    #[serde(default)]
    pub trusted_embeds: Option<serde_json::Value>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct WebConfig {
    #[serde(default)]
    pub head: aether_web_ssr::web::WebHeadConfig,
    #[serde(default)]
    pub sdk_dir: Option<String>,
    #[serde(default)]
    pub styles_dir: Option<String>,
    #[serde(default)]
    pub framework: Option<String>,
    /// `web.plugins` as written; read only through [`AppConfig::runtime_plan`].
    #[serde(default)]
    pub plugins: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub custom_plugins: Vec<String>,
    /// `web.platform_style`: `"auto"` (default), `"material"` or `"apple"` (STATE_SEMANTICS.md
    /// §30.4).
    #[serde(default)]
    pub platform_style: Option<String>,
}

pub fn custom_plugin_stem(entry: &str) -> Option<String> {
    let stem = Path::new(entry.trim()).file_stem()?.to_str()?.trim();
    if stem.is_empty() || aether_web_ssr::web::is_builtin_plugin(stem) {
        return None;
    }
    Some(stem.to_string())
}

#[derive(Deserialize, Debug, Clone, Default)]
struct RawAppI18nConfig {
    #[serde(default)]
    default_locale: Option<String>,
    #[serde(default)]
    supported_locales: Vec<String>,
    #[serde(default)]
    locales_dir: Option<String>,
    #[serde(default)]
    direction: Option<String>,
    #[serde(default)]
    url_strategy: Option<String>,
    #[serde(default)]
    prefix_default_locale: bool,
    #[serde(default)]
    sources: Vec<String>,
}

/// How a page URL carries its locale (`"i18n.url_strategy"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UrlStrategy {
    /// `?lang=<tag>` (the default): one URL per page, negotiated per request.
    #[default]
    Query,
    /// `/<tag>/<route>`: a virtual, server-generated path prefix per locale.
    /// Nothing exists on disk; the server strips the prefix before routing.
    Prefix,
}

/// Application-level internationalization configuration (`"i18n"` in `aether_app_config.json`).
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(from = "RawAppI18nConfig")]
pub struct AppI18nConfig {
    /// Canonical BCP 47 tag for the default locale. Defaults to `"en"` when omitted.
    pub default_locale: String,
    /// Canonical BCP 47 tags supported by the app. Defaults to `[default_locale]`, and
    /// always includes `default_locale`.
    pub supported_locales: Vec<String>,
    /// Directory containing i18next JSON v4 message catalogs. Defaults to `"locales"`.
    pub locales_dir: String,
    /// Root layout direction policy: `"auto"` (derived per locale), `"ltr"`, or `"rtl"`.
    pub direction: String,
    /// Whether page URLs carry the locale as `?lang=` or as a path prefix.
    pub url_strategy: UrlStrategy,
    /// With [`UrlStrategy::Prefix`], whether the default locale is prefixed
    /// too (`/en/docs`) rather than served unprefixed (`/docs`).
    pub prefix_default_locale: bool,
    /// Catalog sources, relative to the app (`["locales", "android/res"]`).
    /// i18next JSON directories and Android `res` directories may be mixed;
    /// empty means just `locales_dir`.
    pub sources: Vec<String>,
}

impl Default for AppI18nConfig {
    fn default() -> Self {
        Self {
            default_locale: "en".to_string(),
            supported_locales: vec!["en".to_string()],
            locales_dir: "locales".to_string(),
            direction: "auto".to_string(),
            url_strategy: UrlStrategy::Query,
            prefix_default_locale: false,
            sources: Vec::new(),
        }
    }
}

impl AppI18nConfig {
    pub fn new(
        default_locale: Option<&str>,
        supported_locales: &[&str],
        locales_dir: Option<&str>,
        direction: Option<&str>,
    ) -> Self {
        Self::from(RawAppI18nConfig {
            default_locale: default_locale.map(str::to_string),
            supported_locales: supported_locales.iter().map(|s| (*s).to_string()).collect(),
            locales_dir: locales_dir.map(str::to_string),
            direction: direction.map(str::to_string),
            url_strategy: None,
            prefix_default_locale: false,
            sources: Vec::new(),
        })
    }
}

impl From<RawAppI18nConfig> for AppI18nConfig {
    fn from(raw: RawAppI18nConfig) -> Self {
        let mut supported_locales = Vec::new();
        for entry in raw.supported_locales {
            if let Some(canon) = crate::negotiate::canonicalize_tag(&entry) {
                if !supported_locales.contains(&canon) {
                    supported_locales.push(canon);
                }
            }
        }

        let default_locale = raw
            .default_locale
            .as_deref()
            .and_then(crate::negotiate::canonicalize_tag)
            .or_else(|| supported_locales.first().cloned())
            .unwrap_or_else(|| "en".to_string());

        if supported_locales.is_empty() {
            supported_locales.push(default_locale.clone());
        } else if !supported_locales.contains(&default_locale) {
            supported_locales.insert(0, default_locale.clone());
        }

        let locales_dir = raw
            .locales_dir
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "locales".to_string());

        let direction = match raw.direction.as_deref().map(str::trim) {
            Some(d) if d.eq_ignore_ascii_case("ltr") => "ltr".to_string(),
            Some(d) if d.eq_ignore_ascii_case("rtl") => "rtl".to_string(),
            _ => "auto".to_string(),
        };

        let url_strategy = match raw.url_strategy.as_deref().map(str::trim) {
            Some(s) if s.eq_ignore_ascii_case("prefix") => UrlStrategy::Prefix,
            _ => UrlStrategy::Query,
        };

        Self {
            default_locale,
            supported_locales,
            locales_dir,
            direction,
            url_strategy,
            prefix_default_locale: raw.prefix_default_locale,
            sources: raw
                .sources
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub site_url: String,
    #[serde(default)]
    pub base_path: String,
    #[serde(default)]
    pub default_route: String,
    #[serde(default = "default_prefetch")]
    pub prefetch: String,
    #[serde(default)]
    pub errors: HashMap<String, String>,
    #[serde(default)]
    pub dist: String,
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub framework: String,
    #[serde(default)]
    pub offline_mode: String,
    #[serde(default)]
    pub assets: HashMap<String, String>,
    #[serde(default)]
    pub routes: HashMap<String, String>,
    #[serde(default)]
    pub plugins: Vec<String>,
    #[serde(default)]
    pub compiler: AppCompilerConfig,
    #[serde(default)]
    pub scripting: ScriptingSetting,
    #[serde(default)]
    pub kotlin_compiler: KotlinCompilerConfig,
    #[serde(default)]
    pub sandbox: AppSandboxConfig,
    #[serde(default)]
    pub client_versions: Option<String>,
    #[serde(default)]
    pub app_icon: Option<serde_json::Value>,
    #[serde(default)]
    pub icon: Option<serde_json::Value>,
    #[serde(default)]
    pub logo: Option<serde_json::Value>,
    #[serde(default)]
    pub icons: Option<serde_json::Value>,
    #[serde(default)]
    pub markdown_mounts: Vec<serde_json::Value>,
    #[serde(default)]
    pub styles_dir: Option<String>,
    #[serde(default)]
    pub bundles_dir: Option<String>,
    #[serde(default)]
    pub server: ServerNodeConfig,
    #[serde(default)]
    pub framework_styles: aether_web_ssr::css::FrameworkStylesConfig,
    #[serde(default)]
    pub framework_scripts: aether_web_ssr::css::FrameworkScriptsConfig,
    #[serde(default)]
    pub app_styles: aether_web_ssr::css::AppStylesConfig,
    #[serde(default)]
    pub web: WebConfig,
    #[serde(default)]
    pub i18n: AppI18nConfig,
    /// Server action transports (`http` / `grpc`) per endpoint. The compilers
    /// resolve it into each `ServerActionParams`; see
    /// [`aether_common::endpoints`]. Kept raw so a malformed section is a
    /// compiler diagnostic rather than a server startup failure.
    #[serde(default)]
    pub endpoints: Option<serde_json::Value>,
    /// The top-level `auth` section ([`aether_common::auth`]), kept raw like
    /// `endpoints`; the bundler validates it.
    #[serde(default)]
    pub auth: Option<serde_json::Value>,
    /// The top-level `media` section ([`aether_common::media`]), kept raw like
    /// `auth`; the bundler validates it.
    #[serde(default)]
    pub media: Option<serde_json::Value>,
    /// The top-level `notifications` section ([`aether_common::notifications`]),
    /// kept raw like `auth` and `media`; the bundler validates it.
    #[serde(default)]
    pub notifications: Option<serde_json::Value>,
    /// The top-level `mcp` section ([`aether_common::mcp_config`]), kept raw
    /// like `auth`; read through [`AppConfig::mcp_config`].
    #[serde(default)]
    pub mcp: Option<serde_json::Value>,
    /// The top-level `native_views` package and capability overrides
    /// (`{"@aether/three-live": {"version": "^2.0", "untrusted": {"allow": [...]}}}`).
    #[serde(default)]
    pub native_views: Option<serde_json::Value>,
    #[serde(default)]
    pub app_kind: Option<String>,
    #[serde(default)]
    pub audit_viewports: Option<String>,
    /// The web offline options (`offline` / `web.offline` object,
    /// [`aether_common::offline::OfflineWebConfig`]), read from the raw config.
    #[serde(skip)]
    pub offline_web: aether_common::offline::OfflineWebConfig,
    #[serde(skip)]
    pub app_config_path: PathBuf,
    #[serde(skip)]
    pub base_dir: PathBuf,
    #[serde(skip)]
    pub dist_native_views_dir: PathBuf,
}

impl AppConfig {
    /// The plugin-related parts of the app's config, as the JSON
    /// `aether_runtime_plan::resolve` reads.
    fn plugin_config_json(&self) -> serde_json::Value {
        let mut cfg = serde_json::json!({
            "web": {
                "plugins": self.web.plugins,
                "custom_plugins": self.web.custom_plugins,
            },
            "sandbox": {"trusted_routes": self.sandbox.trusted_routes},
        });
        if !self.web.head.plugins.is_empty() {
            cfg["web"]["head"] = serde_json::json!({"plugins": self.web.head.plugins});
        }
        if !self.plugins.is_empty() {
            cfg["plugins"] = serde_json::json!(self.plugins);
        }
        if let Some(e) = &self.endpoints {
            cfg["endpoints"] = e.clone();
        }
        if let Some(n) = &self.notifications {
            cfg["notifications"] = n.clone();
        }
        if !self.markdown_mounts.is_empty() {
            cfg["markdown_mounts"] = serde_json::json!(self.markdown_mounts);
        }
        cfg
    }

    /// The app's web runtime plan (`aether_runtime_plan::resolve`): the plugins
    /// its runtime bundles and loads lazily, or every problem with `web.plugins`.
    pub fn runtime_plan(
        &self,
        mode: aether_runtime_plan::Mode,
    ) -> Result<aether_runtime_plan::Plan, aether_runtime_plan::PlanError> {
        let name = if self.app_config_path.as_os_str().is_empty() {
            "aether_app_config.json".to_string()
        } else {
            self.app_config_path.display().to_string()
        };
        aether_runtime_plan::resolve(&self.plugin_config_json(), mode, &name)
    }

    pub fn is_plugin_enabled(&self, plugin_name: &str) -> bool {
        self.runtime_plan(aether_runtime_plan::Mode::Production)
            .is_ok_and(|plan| plan.has(plugin_name))
    }

    /// How pages load each plugin (the plan's `head`). A misconfigured
    /// `web.plugins` is reported once and loads none.
    pub fn get_plugins_head_config(
        &self,
    ) -> std::collections::BTreeMap<String, aether_web_ssr::web::PluginDetails> {
        match self.runtime_plan(aether_runtime_plan::Mode::Production) {
            Ok(plan) => plan.head,
            Err(e) => {
                static REPORTED: std::sync::Once = std::sync::Once::new();
                REPORTED.call_once(|| eprintln!("❌ {e}"));
                std::collections::BTreeMap::new()
            }
        }
    }

    pub fn is_route_trusted(&self, route: &str) -> bool {
        aether_web_ssr::route::is_route_trusted(route, &self.sandbox.trusted_routes)
            || aether_common::route::is_studio_framework_route(route)
            || aether_common::route::is_markdown_mount_route(
                route,
                &self.markdown_mounts,
                &self.base_path,
            )
            || crate::jit::is_markdown_route(route)
    }

    pub fn is_rpc_allowed(&self, endpoint: &str) -> bool {
        aether_web_ssr::route::is_rpc_allowed(endpoint, &self.sandbox.allowed_rpc)
    }

    /// Resolves the capability policy for `component`, combining the package's
    /// manifest / staged `native_views.json` defaults with any `native_views`
    /// override in `aether_app_config.json`. Invalid overrides fail closed.
    pub fn native_view_capability_policy(
        &self,
        component: &str,
    ) -> Option<aether_web_ssr::native_views::NativeViewCapabilityPolicy> {
        use aether_web_ssr::native_views::NativeViewCapabilityPolicy;

        let base_policy =
            aether_web_ssr::native_views::default_native_view_capability_policy(component)
                .or_else(|| {
                    if !self.dist_native_views_dir.as_os_str().is_empty() {
                        let stamp_path = self.dist_native_views_dir.join("native_views.json");
                        if let Ok(text) = std::fs::read_to_string(&stamp_path) {
                            if let Ok(stamp) = serde_json::from_str::<serde_json::Value>(&text) {
                                if let Some(entry) =
                                    stamp.pointer(&format!("/policies/{component}"))
                                {
                                    return NativeViewCapabilityPolicy::from_stamp_entry(
                                        component, component, entry,
                                    );
                                }
                            }
                        }
                    }
                    None
                })
                .or_else(|| {
                    let mut roots = Vec::new();
                    if !self.base_dir.as_os_str().is_empty() {
                        roots.push(self.base_dir.join("src/native_views"));
                        roots.push(self.base_dir.join("native_views"));
                    }
                    let proj = resolve_project_root();
                    roots.push(proj.join("native_views"));
                    let crate_repo_root = Path::new(file!())
                        .parent()
                        .and_then(Path::parent)
                        .and_then(Path::parent)
                        .unwrap_or_else(|| Path::new(""));
                    roots.push(crate_repo_root.join("native_views"));
                    if let (Ok(srcdir), Ok(ws)) =
                        (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE"))
                    {
                        roots.push(
                            Path::new(&srcdir).join(ws).join(crate_repo_root).join("native_views"),
                        );
                    }
                    for root in roots {
                        let Ok(entries) = std::fs::read_dir(&root) else { continue };
                        for entry in entries.flatten() {
                            let mpath = entry.path().join("aether_native_view.json");
                            let Ok(text) = std::fs::read_to_string(&mpath) else { continue };
                            let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text)
                            else {
                                continue;
                            };
                            if manifest.get("component").and_then(|c| c.as_str()) == Some(component)
                            {
                                return NativeViewCapabilityPolicy::from_manifest(&manifest);
                            }
                        }
                    }
                    None
                })?;

        let Some(serde_json::Value::Object(ref nv_map)) = self.native_views else {
            return Some(base_policy);
        };
        let entry_opt =
            nv_map.get(&base_policy.package).or_else(|| nv_map.get(component)).or_else(|| {
                nv_map
                    .iter()
                    .find_map(|(k, v)| (k.ends_with(&format!("/{component}"))).then_some(v))
            });
        let Some(serde_json::Value::Object(entry_obj)) = entry_opt else {
            return Some(base_policy);
        };
        let Some(untrusted_val) = entry_obj.get("untrusted") else {
            return Some(base_policy);
        };
        match base_policy.with_app_untrusted_override(untrusted_val) {
            Ok(overridden) => Some(overridden),
            Err(err) => {
                eprintln!(
                    "❌ [Native Views Security] Invalid `native_views` untrusted override for `{}`: {err}; failing closed.",
                    base_policy.package
                );
                let mut closed = base_policy;
                closed.untrusted_allow.clear();
                closed.untrusted_origins.clear();
                closed.untrusted_blocked = true;
                Some(closed)
            }
        }
    }

    /// The canonical `dist/` directory for this app configuration.
    pub fn dist_dir(&self) -> PathBuf {
        if !self.dist.is_empty() && Path::new(&self.dist).is_absolute() {
            return PathBuf::from(&self.dist);
        }
        let project_root = resolve_project_root();
        let base_dir = if !self.base_dir.as_os_str().is_empty() {
            self.base_dir.clone()
        } else {
            project_root.clone()
        };
        resolve_canonical_dist_dir(&project_root, &base_dir, &self.dist)
    }

    /// The validated `mcp` section and `sandbox.trusted_embeds`
    /// ([`aether_common::mcp_config::McpConfig`]); empty when both are absent.
    pub fn mcp_config(&self) -> Result<aether_common::mcp_config::McpConfig, String> {
        let mut raw = serde_json::Map::new();
        if let Some(mcp) = &self.mcp {
            raw.insert("mcp".to_string(), mcp.clone());
        }
        if let Some(rules) = &self.sandbox.trusted_embeds {
            raw.insert("sandbox".to_string(), serde_json::json!({ "trusted_embeds": rules }));
        }
        aether_common::mcp_config::McpConfig::from_app_config(&serde_json::Value::Object(raw))
    }

    /// The parsed `endpoints` section (empty when absent).
    pub fn endpoints_config(
        &self,
    ) -> Result<
        aether_common::endpoints::EndpointsConfig,
        aether_common::endpoints::EndpointsConfigError,
    > {
        self.endpoints.as_ref().map_or_else(
            || Ok(aether_common::endpoints::EndpointsConfig::default()),
            aether_common::endpoints::EndpointsConfig::from_json,
        )
    }

    /// The parsed [`aether_common::auth::AuthPolicy`] for this app config
    /// (defaults to `EndpointAuth::None` with no origins when absent or invalid).
    pub fn auth_policy(&self) -> aether_common::auth::AuthPolicy {
        let mut raw = serde_json::Map::new();
        if let Some(auth) = &self.auth {
            raw.insert("auth".to_string(), auth.clone());
        }
        if let Some(endpoints) = &self.endpoints {
            raw.insert("endpoints".to_string(), endpoints.clone());
        }
        if let Some(notifications) = &self.notifications {
            raw.insert("notifications".to_string(), notifications.clone());
        }
        let raw = serde_json::Value::Object(raw);
        aether_common::auth::AuthPolicy::from_app_config(&raw).unwrap_or_default()
    }

    /// Whether `route` (with or without leading `/`) requires an authenticated
    /// principal by default when a server [`crate::auth::Authenticator`] is
    /// configured. Configured error screens (`errors.401`, `errors.default`,
    /// etc.) and built-in debug/error routes never require authentication so an
    /// unauthenticated 401 fallback screen can always render.
    pub fn route_requires_auth(&self, route: &str) -> bool {
        let clean = route.trim_start_matches('/');
        if self.is_auth_exempt_route(clean) {
            return false;
        }
        self.auth_policy().mode.is_enabled()
    }

    /// Routes that never require authentication, whatever `server.auth` says,
    /// so a signed-out user can always reach them: the built-in error, debug
    /// and Studio routes, every configured `errors.*` screen, and the login
    /// route ([`Self::login_route`]).
    pub fn is_auth_exempt_route(&self, route: &str) -> bool {
        let clean = route.trim_start_matches('/');
        matches!(
            clean,
            "401"
                | "404"
                | "500"
                | "error"
                | "_aether/error"
                | "debug"
                | "_aether/debug"
                | "dev_menu"
                | "_aether/dev_menu"
                | "studio"
                | "_aether/studio"
        ) || clean.starts_with("studio/")
            || clean.starts_with("_aether/")
            || self.errors.values().any(|r| r.trim_start_matches('/') == clean)
            || self.login_route().trim_start_matches('/') == clean
    }

    /// The app's sign-in screen: `auth.login_route` when set, else the
    /// convention [`aether_common::auth::DEFAULT_LOGIN_ROUTE`] (`/login`, from
    /// `src/login.tsx` or `src/login.kt`).
    pub fn login_route(&self) -> String {
        aether_common::auth::login_route_from_auth_section(self.auth.as_ref())
    }

    /// Where an unauthenticated request goes, in order (§22 rule 3): the
    /// `errors.401` screen, the login route, then `errors.default`. Empty
    /// entries and `requested_route` itself are skipped; the caller renders
    /// the first one that resolves to a screen.
    pub fn unauthenticated_route_candidates(&self, requested_route: &str) -> Vec<String> {
        let req_clean = requested_route.trim_start_matches('/');
        let mut out: Vec<String> = Vec::new();
        let candidates = [
            self.errors.get("401").cloned(),
            Some(self.login_route()),
            self.errors.get("default").cloned(),
        ];
        for cand in candidates.into_iter().flatten() {
            let clean = cand.trim_start_matches('/');
            if clean.is_empty() || clean == req_clean || out.iter().any(|o| o == clean) {
                continue;
            }
            out.push(clean.to_string());
        }
        out
    }

    /// The app's credential policy as the JSON full pages carry for the web
    /// runtime (`{"mode":"bearer","origins":[..]}`), or `None` when the app
    /// configures no credentials (or a malformed `auth`, which the bundler
    /// reports).
    pub fn auth_policy_json(&self) -> Option<String> {
        let mut raw = serde_json::Map::new();
        if let Some(auth) = &self.auth {
            raw.insert("auth".to_string(), auth.clone());
        }
        if let Some(endpoints) = &self.endpoints {
            raw.insert("endpoints".to_string(), endpoints.clone());
        }
        if let Some(notifications) = &self.notifications {
            raw.insert("notifications".to_string(), notifications.clone());
        }
        if !self.errors.is_empty() {
            raw.insert("errors".to_string(), serde_json::json!(self.errors));
        }
        let raw = serde_json::Value::Object(raw);
        aether_common::auth::AuthPolicy::page_json_for_app_config(&raw)
    }

    /// The parsed [`aether_common::notifications::NotificationsPolicy`] for this app config.
    pub fn notifications_policy(
        &self,
    ) -> Option<aether_common::notifications::NotificationsPolicy> {
        let notifications = self.notifications.clone()?;
        let mut raw = serde_json::Map::new();
        raw.insert("notifications".to_string(), notifications);
        if let Some(app_kind) = &self.app_kind {
            raw.insert("app_kind".to_string(), serde_json::Value::String(app_kind.clone()));
        }
        aether_common::notifications::NotificationsPolicy::from_app_config(
            &serde_json::Value::Object(raw),
        )
        .ok()
    }

    /// The app's notifications policy as the JSON tag full pages carry (`__AE_NOTIFICATIONS__`,
    /// [`aether_common::notifications::NotificationsPolicy::page_json_for_app_config`]), or `None`
    /// when the app enables no notifications capability.
    pub fn notifications_policy_json(&self, app_routes: &[String]) -> Option<String> {
        let notifications = self.notifications.clone()?;
        let mut raw = serde_json::Map::new();
        raw.insert("notifications".to_string(), notifications);
        if let Some(app_kind) = &self.app_kind {
            raw.insert("app_kind".to_string(), serde_json::Value::String(app_kind.clone()));
        }
        if let Some(version) = &self.version {
            raw.insert("version".to_string(), serde_json::Value::String(version.clone()));
        }
        aether_common::notifications::NotificationsPolicy::page_json_for_app_config_with_routes(
            &serde_json::Value::Object(raw),
            app_routes,
        )
    }

    /// The app's media policy as the JSON tag full pages carry (`__AE_MEDIA__`,
    /// [`aether_common::media::MediaPolicy::page_json_for_app_config`]), or `None` when the app
    /// enables no media capability (or its `media` is malformed, which the bundler reports).
    pub fn media_policy_json(&self) -> Option<String> {
        let media = self.media.clone()?;
        aether_common::media::MediaPolicy::page_json_for_app_config(
            &serde_json::json!({ "media": media }),
        )
    }

    pub fn is_scripting_enabled(&self) -> bool {
        self.scripting.is_enabled()
    }

    pub fn get_compiler_profile(&self) -> CompilerProfile {
        self.compiler
            .profile
            .as_deref()
            .and_then(CompilerProfile::from_str_opt)
            .unwrap_or(CompilerProfile::Parity)
    }

    pub fn is_audit_enabled(&self) -> bool {
        self.compiler.audit.unwrap_or(true)
    }

    pub fn get_audit_viewports(&self) -> Option<&str> {
        self.compiler.audit_viewports.as_deref().or(self.audit_viewports.as_deref())
    }

    pub fn get_prefetch_mode(&self) -> &str {
        if self.prefetch.is_empty() {
            "hover"
        } else {
            &self.prefetch
        }
    }

    pub fn get_debug_route(&self) -> Option<&str> {
        self.errors
            .get("debug")
            .or_else(|| self.errors.get("500"))
            .or_else(|| self.errors.get("default"))
            .map(|s| s.as_str())
    }

    pub fn get_dev_error_route(&self) -> Option<&str> {
        self.get_debug_route()
    }

    pub fn get_prod_500_route(&self) -> Option<&str> {
        self.errors.get("500").or_else(|| self.errors.get("default")).map(|s| s.as_str())
    }

    pub fn get_prod_error_route(&self) -> Option<&str> {
        self.errors.get("default").or_else(|| self.errors.get("500")).map(|s| s.as_str())
    }
}

/// Checks `app_kind` and `sandbox.external_routes`, the policy the bundler
/// stamps into shipped bundles (see [`aether_common::app_policy`]).
pub fn check_app_policy(config: &serde_json::Value) -> Result<(), String> {
    aether_common::app_policy::AppPolicy::from_config(config).map(|_| ())
}

pub static APP_CONFIG_CACHE: std::sync::RwLock<Option<std::sync::Arc<AppConfig>>> =
    std::sync::RwLock::new(None);

pub fn init_app_config() -> std::sync::Arc<AppConfig> {
    let project_root = resolve_project_root();
    let (cfg_path, base_dir) = resolve_app_config_path_raw(&project_root);

    let mut explicit_tokens = false;
    let mut explicit_global_styles = false;
    let mut config: AppConfig = if cfg_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&cfg_path) {
            let mut parsed: AppConfig = serde_json::from_str(&content).unwrap_or_default();
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                // The bundler refuses an invalid external-route policy; the dev
                // server only serves, so it says so loudly instead of exiting.
                if let Err(e) = check_app_policy(&val) {
                    eprintln!("❌ {}: {}", cfg_path.display(), e);
                }
                // Likewise a malformed `mcp` section: MCP App embeds then fail
                // to resolve (500) until it is fixed.
                if let Err(e) = aether_common::mcp_config::McpConfig::from_app_config(&val) {
                    eprintln!("❌ {}: {}", cfg_path.display(), e);
                }
                if let Some(off_str) = val.get("offline").and_then(|v| v.as_str()) {
                    parsed.offline_mode = off_str.to_string();
                } else if let Some(mode) =
                    aether_common::offline::OfflineWebConfig::mode_from_app_config(&val)
                {
                    parsed.offline_mode = mode;
                }
                parsed.offline_web =
                    aether_common::offline::OfflineWebConfig::from_app_config(&val);
                if val
                    .pointer("/app_styles/tokens")
                    .or_else(|| val.pointer("/styles/tokens_config"))
                    .is_some()
                {
                    explicit_tokens = true;
                }
                if let Some(gs_val) = val
                    .pointer("/app_styles/global_styles")
                    .or_else(|| val.pointer("/styles/global_styles"))
                    .or_else(|| val.pointer("/web/global_styles"))
                {
                    explicit_global_styles = true;
                    if parsed.app_styles.global_styles.is_empty() {
                        if let Some(arr) = gs_val.as_array() {
                            for item in arr {
                                if let Some(rel) = item.as_str() {
                                    parsed.app_styles.global_styles.push(rel.to_string());
                                }
                            }
                        }
                    }
                }
            }
            parsed
        } else {
            AppConfig::default()
        }
    } else {
        AppConfig::default()
    };

    config.app_config_path = cfg_path;
    config.base_dir = base_dir.clone();

    let src_dir_rel =
        if config.src.is_empty() { "src" } else { config.src.trim_start_matches("./") };
    let app_src_dir = base_dir.join(src_dir_rel);
    if !explicit_tokens
        && config.app_styles.tokens.is_none()
        && app_src_dir.join("styles/tokens.json").exists()
    {
        config.app_styles.tokens = Some("styles/tokens.json".to_string());
    }
    if !explicit_global_styles
        && config.app_styles.global_styles.is_empty()
        && app_src_dir.join("styles/global.css").exists()
    {
        config.app_styles.global_styles.push("styles/global.css".to_string());
    }

    let resolved_dist = resolve_canonical_dist_dir(&project_root, &base_dir, &config.dist);
    config.dist = resolved_dist.to_string_lossy().to_string();

    let native_views_rel =
        config.assets.get("native_views").map(|s| s.as_str()).unwrap_or("native_views");
    let nv_in_dist = resolved_dist.join(native_views_rel);
    config.dist_native_views_dir =
        if nv_in_dist.exists() { nv_in_dist } else { base_dir.join("dist").join(native_views_rel) };

    if config.default_route.is_empty() {
        config.default_route = "/".to_string();
    }

    config.normalize_base_path();

    let arc = std::sync::Arc::new(config);
    if let Ok(mut lock) = APP_CONFIG_CACHE.write() {
        *lock = Some(arc.clone());
    }
    if let Ok(mut cat_lock) = CATALOG_BUNDLE_CACHE.write() {
        *cat_lock = Some(load_catalog_bundle_for_config(&arc));
    }
    crate::jit::web::reload_web_head_config_cache();
    arc
}

impl AppConfig {
    pub fn normalize_base_path(&mut self) {
        let bp = {
            let b = self.base_path.trim();
            if b.is_empty() || b == "/" {
                String::new()
            } else if b.starts_with('/') {
                b.trim_end_matches('/').to_string()
            } else {
                format!("/{}", b.trim_end_matches('/'))
            }
        };
        if self.icon.is_some() {
            if self.app_icon.is_some() {
                eprintln!(
                    "⚠️  [Server Config Warning] top-level `icon` in aether_app_config.json is deprecated and ignored because `app_icon` is also set"
                );
            } else {
                eprintln!(
                    "⚠️  [Server Config Warning] top-level `icon` in aether_app_config.json is deprecated; rename it to `app_icon`"
                );
            }
        }
        aether_md_compiler::apply_default_logo_to_mounts(
            &mut self.markdown_mounts,
            self.app_icon.as_ref().or(self.icon.as_ref()).or(self.logo.as_ref()),
        );
        aether_common::route::extend_trusted_routes_with_markdown_mounts(
            &mut self.sandbox.trusted_routes,
            &self.markdown_mounts,
            &bp,
        );
        if !bp.is_empty() {
            let bp_no_slash = bp.trim_start_matches('/');
            let mut extra_trusted = Vec::new();
            for tr in &self.sandbox.trusted_routes {
                let trimmed = tr.trim_start_matches('/');
                if !trimmed.starts_with(bp_no_slash) {
                    extra_trusted.push(format!("{}/{}", bp_no_slash, trimmed));
                }
            }
            self.sandbox.trusted_routes.extend(extra_trusted);
        }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_APP_CONFIG_OVERRIDE: std::cell::RefCell<Option<std::sync::Arc<AppConfig>>> = const { std::cell::RefCell::new(None) };
    static TEST_CATALOG_BUNDLE_OVERRIDE: std::cell::RefCell<Option<std::sync::Arc<aether_i18n_catalog::CatalogBundle>>> = const { std::cell::RefCell::new(None) };
}

/// Makes `cfg` the app config this test thread reads until the guard drops, which restores
/// what the thread read before. Unlike writing `APP_CONFIG_CACHE`, it is invisible to tests
/// running on other threads, which neither see it nor overwrite it mid-test. A
/// `#[tokio::test]` runs its requests on its own thread, so handlers read it too.
#[cfg(test)]
#[must_use]
pub fn override_app_config_for_test(cfg: AppConfig) -> TestAppConfigGuard {
    let prev = TEST_APP_CONFIG_OVERRIDE.with(|cell| cell.replace(Some(std::sync::Arc::new(cfg))));
    TestAppConfigGuard { prev }
}

/// Restores the test thread's previous app config (see [`override_app_config_for_test`]).
#[cfg(test)]
pub struct TestAppConfigGuard {
    prev: Option<std::sync::Arc<AppConfig>>,
}

#[cfg(test)]
impl Drop for TestAppConfigGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        TEST_APP_CONFIG_OVERRIDE.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

#[cfg(test)]
pub fn set_test_app_config_override(cfg: Option<AppConfig>) {
    TEST_APP_CONFIG_OVERRIDE.with(|cell| {
        *cell.borrow_mut() = cfg.map(std::sync::Arc::new);
    });
}

#[cfg(test)]
pub fn set_test_catalog_bundle_override(
    bundle: Option<std::sync::Arc<aether_i18n_catalog::CatalogBundle>>,
) {
    TEST_CATALOG_BUNDLE_OVERRIDE.with(|cell| {
        *cell.borrow_mut() = bundle;
    });
}

pub static CATALOG_BUNDLE_CACHE: std::sync::RwLock<
    Option<std::sync::Arc<aether_i18n_catalog::CatalogBundle>>,
> = std::sync::RwLock::new(None);

pub fn resolve_locales_dir(app_cfg: &AppConfig) -> PathBuf {
    let raw = if app_cfg.i18n.locales_dir.trim().is_empty() {
        "locales"
    } else {
        app_cfg.i18n.locales_dir.trim()
    };
    let p = Path::new(raw);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if !app_cfg.base_dir.as_os_str().is_empty() {
        let cand = app_cfg.base_dir.join(p);
        if cand.exists() {
            return cand;
        }
    }
    let proj = resolve_project_root();
    let app_cand = proj.join("apps/aetherux").join(p);
    if app_cand.exists() {
        return app_cand;
    }
    proj.join(p)
}

pub fn load_catalog_bundle_for_config(
    app_cfg: &AppConfig,
) -> std::sync::Arc<aether_i18n_catalog::CatalogBundle> {
    let locales_dir = resolve_locales_dir(app_cfg);
    // `i18n.sources` entries that are Android `res` directories are imported
    // (`P7b`); i18next JSON in `locales_dir` wins on conflicts.
    let android_res_dirs: Vec<PathBuf> = app_cfg
        .i18n
        .sources
        .iter()
        .map(|src| {
            let p = Path::new(src);
            if p.is_absolute() || app_cfg.base_dir.as_os_str().is_empty() {
                p.to_path_buf()
            } else {
                app_cfg.base_dir.join(p)
            }
        })
        .filter(|p| aether_i18n_catalog::android_strings::is_android_res_dir(p))
        .collect();
    let bundle = aether_i18n_catalog::CatalogBundle::load_from_sources(
        &locales_dir,
        &android_res_dirs,
        &app_cfg.i18n.default_locale,
        &app_cfg.i18n.supported_locales,
    )
    .unwrap_or_else(|_| {
        aether_i18n_catalog::CatalogBundle::empty(
            &app_cfg.i18n.default_locale,
            &app_cfg.i18n.supported_locales,
        )
    });
    std::sync::Arc::new(bundle)
}

pub fn reload_catalog_bundle() -> std::sync::Arc<aether_i18n_catalog::CatalogBundle> {
    let app_cfg = get_cached_app_config();
    let bundle = load_catalog_bundle_for_config(&app_cfg);
    if let Ok(mut guard) = CATALOG_BUNDLE_CACHE.write() {
        *guard = Some(bundle.clone());
    }
    bundle
}

pub fn get_cached_catalog_bundle() -> std::sync::Arc<aether_i18n_catalog::CatalogBundle> {
    #[cfg(test)]
    if let Some(bundle) = TEST_CATALOG_BUNDLE_OVERRIDE.with(|cell| cell.borrow().clone()) {
        return bundle;
    }
    #[cfg(test)]
    if let Some(ref cfg) = TEST_APP_CONFIG_OVERRIDE.with(|cell| cell.borrow().clone()) {
        return load_catalog_bundle_for_config(cfg);
    }
    if let Ok(guard) = CATALOG_BUNDLE_CACHE.read() {
        if let Some(ref bundle) = *guard {
            return bundle.clone();
        }
    }
    reload_catalog_bundle()
}

pub fn get_cached_app_config() -> std::sync::Arc<AppConfig> {
    #[cfg(test)]
    if let Some(cfg) = TEST_APP_CONFIG_OVERRIDE.with(|cell| cell.borrow().clone()) {
        return cfg;
    }
    if let Ok(guard) = APP_CONFIG_CACHE.read() {
        if let Some(ref cfg) = *guard {
            return cfg.clone();
        }
    }
    init_app_config()
}

pub fn is_plugin_enabled(plugin_name: &str) -> bool {
    get_cached_app_config().is_plugin_enabled(plugin_name)
}

pub fn get_app_compiler_config() -> AppCompilerConfig {
    get_cached_app_config().compiler.clone()
}

#[derive(Deserialize, Debug, Clone)]
pub struct RoutingConfig {
    #[serde(default = "default_dist_dir")]
    pub dist_dir: String,
    #[serde(default = "default_src_dir")]
    pub src_dir: String,
    #[serde(default = "default_landing_path")]
    pub default_landing_path: String,
    #[serde(default)]
    pub static_mounts: HashMap<String, String>,
    #[serde(default)]
    pub routes: HashMap<String, String>,
}

pub fn get_custom_stylesheets() -> Vec<String> {
    get_cached_app_config().app_styles.global_styles.clone()
}

impl Default for RoutingConfig {
    fn default() -> Self {
        let mut static_mounts = HashMap::new();
        static_mounts.insert("/layouts".to_string(), ".aether_cache/layouts".to_string());
        Self {
            dist_dir: default_dist_dir(),
            src_dir: default_src_dir(),
            default_landing_path: default_landing_path(),
            static_mounts,
            routes: HashMap::new(),
        }
    }
}

pub fn resolve_app_config_path_raw(project_root: &Path) -> (PathBuf, PathBuf) {
    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if (args[i] == "--app-config" || args[i] == "--config") && i + 1 < args.len() {
            let p = PathBuf::from(&args[i + 1]);
            let path = if p.is_absolute() { p } else { project_root.join(p) };
            if path.exists() {
                let base_dir = path.parent().unwrap_or(project_root).to_path_buf();
                return (path, base_dir);
            }
        } else if args[i].starts_with("--app-config=") {
            let p = PathBuf::from(args[i].replace("--app-config=", ""));
            let path = if p.is_absolute() { p } else { project_root.join(p) };
            if path.exists() {
                let base_dir = path.parent().unwrap_or(project_root).to_path_buf();
                return (path, base_dir);
            }
        } else if args[i].starts_with("--config=") {
            let p = PathBuf::from(args[i].replace("--config=", ""));
            let path = if p.is_absolute() { p } else { project_root.join(p) };
            if path.exists() {
                let base_dir = path.parent().unwrap_or(project_root).to_path_buf();
                return (path, base_dir);
            }
        }
    }
    let app_candidate = project_root.join("apps/aetherux/aether_app_config.json");
    if app_candidate.exists() {
        let base_dir = app_candidate.parent().unwrap_or(project_root).to_path_buf();
        return (app_candidate, base_dir);
    }
    let direct_cfg = project_root.join("aether_app_config.json");
    let base_dir = direct_cfg.parent().unwrap_or(project_root).to_path_buf();
    (direct_cfg, base_dir)
}

pub fn resolve_canonical_dist_dir(
    project_root: &Path,
    app_base_dir: &Path,
    raw_dist: &str,
) -> PathBuf {
    let cli_dist = std::env::args()
        .position(|r| r == "--dist" || r == "-d")
        .and_then(|i| std::env::args().nth(i + 1))
        .or_else(|| {
            std::env::args().find(|a| a.starts_with("--dist=")).map(|a| a.replace("--dist=", ""))
        })
        .or_else(|| std::env::var("AETHER_DIST_DIR").ok().filter(|s| !s.is_empty()));

    if let Some(dir) = cli_dist {
        let p = PathBuf::from(&dir);
        if p.is_absolute() {
            return p;
        }
        let bwd = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
            .or_else(|| std::env::var_os("BUILD_WORKING_DIRECTORY"))
            .map(PathBuf::from);
        if let Some(ref bwd_path) = bwd {
            let wp = bwd_path.join(&p);
            if wp.exists() {
                return std::fs::canonicalize(&wp).unwrap_or(wp);
            }
        }
        if let Some(ws) = resolve_bazel_workspace_root(project_root) {
            let wp = ws.join(&p);
            if wp.exists() {
                return std::fs::canonicalize(&wp).unwrap_or(wp);
            }
        }
        let pr_p = project_root.join(&p);
        if pr_p.exists() {
            return std::fs::canonicalize(&pr_p).unwrap_or(pr_p);
        }
        let cwd_p = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(&p);
        if cwd_p.exists() {
            return std::fs::canonicalize(&cwd_p).unwrap_or(cwd_p);
        }
        return app_base_dir.join(&p);
    }

    let dist_clean = if raw_dist.is_empty() { "dist" } else { raw_dist.trim_start_matches("./") };
    if Path::new(dist_clean).is_absolute() {
        return PathBuf::from(dist_clean);
    }

    let rel_app = app_base_dir.strip_prefix(project_root).unwrap_or(Path::new(""));
    if let Ok(out_root) = std::env::var("AETHER_OUT_ROOT") {
        if !out_root.is_empty() {
            let out_p = PathBuf::from(&out_root).join(rel_app).join(dist_clean);
            if out_p.exists() {
                return out_p;
            }
            let out_direct = PathBuf::from(&out_root).join(dist_clean);
            if out_direct.exists() {
                return out_direct;
            }
        }
    }
    let bazel_bin_p = project_root.join("bazel-bin").join(rel_app).join(dist_clean);
    if bazel_bin_p.exists() {
        return bazel_bin_p;
    }

    app_base_dir.join(dist_clean)
}

#[derive(Debug, Clone)]
pub struct ServerPaths {
    pub project_root: PathBuf,
    pub app_config_path: PathBuf,
    pub app_base_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub cache_dir: PathBuf,
}

static SERVER_PATHS_CACHE: std::sync::OnceLock<ServerPaths> = std::sync::OnceLock::new();

pub fn server_paths() -> &'static ServerPaths {
    SERVER_PATHS_CACHE.get_or_init(|| {
        let project_root = resolve_project_root();
        let cfg = get_cached_app_config();
        let app_config_path = if cfg.app_config_path.is_absolute() {
            cfg.app_config_path.clone()
        } else {
            project_root.join(&cfg.app_config_path)
        };
        let app_base_dir = cfg.base_dir.clone();
        let dist_dir = resolve_canonical_dist_dir(&project_root, &app_base_dir, &cfg.dist);
        let cache_dir = project_root.join(".cache/aether");
        ServerPaths { project_root, app_config_path, app_base_dir, dist_dir, cache_dir }
    })
}

pub fn resolve_app_config_path() -> Option<(PathBuf, PathBuf)> {
    let paths = server_paths();
    Some((paths.app_config_path.clone(), paths.app_base_dir.clone()))
}

fn default_dist_dir() -> String {
    let paths = server_paths();
    if let Ok(rel) = paths.dist_dir.strip_prefix(&paths.project_root) {
        return rel.to_string_lossy().to_string();
    }
    paths.dist_dir.to_string_lossy().to_string()
}

fn default_src_dir() -> String {
    let project_root = resolve_project_root();
    let cfg = get_cached_app_config();
    let rel_clean = if cfg.src.is_empty() { "src" } else { cfg.src.trim_start_matches("./") };
    let resolved = cfg.base_dir.join(rel_clean);
    if let Ok(rel) = resolved.strip_prefix(&project_root) {
        return rel.to_string_lossy().to_string();
    }
    resolved.to_string_lossy().to_string()
}

fn default_landing_path() -> String {
    String::new()
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct ServerConfig {
    #[serde(default)]
    pub server: ServerNodeConfig,
    #[serde(default)]
    pub compiler_daemon: CompilerDaemonConfig,
    #[serde(default)]
    pub routing: RoutingConfig,
}

impl ServerConfig {
    pub fn compression_dictionary_path(&self) -> Option<&str> {
        if self.server.compression_dictionary {
            Some("protocol/dictionary/aether_v1.dict")
        } else {
            None
        }
    }
}

pub fn parse_daemon_addr(url_str: &str) -> Option<String> {
    let without_prefix = url_str.trim_start_matches("http://").trim_start_matches("https://");
    let host_port = without_prefix.split('/').next()?;
    Some(host_port.to_string())
}

pub fn get_default_route() -> String {
    let cfg = get_cached_app_config();
    let mut clean = cfg.default_route.trim_start_matches('/');
    for ext in &[".html", ".json", ".pb", ".tsx", ".kt", ".kts", ".swift", ".dart", ".md"] {
        if let Some(stripped) = clean.strip_suffix(ext) {
            clean = stripped;
        }
    }
    if clean.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", clean)
    }
}

pub fn get_base_path() -> String {
    let cfg = get_cached_app_config();
    let b = cfg.base_path.trim();
    if b.is_empty() || b == "/" {
        "".to_string()
    } else if b.starts_with('/') {
        b.trim_end_matches('/').to_string()
    } else {
        format!("/{}", b.trim_end_matches('/'))
    }
}

pub fn strip_base_path_with<'a>(route_or_path: &'a str, bp: &str) -> &'a str {
    if bp.is_empty() || bp == "/" {
        return route_or_path;
    }
    let bp_no_slash = bp.trim_start_matches('/');
    let trimmed = route_or_path.trim();
    if trimmed == bp
        || trimmed == bp_no_slash
        || trimmed.strip_prefix(bp).map_or(false, |r| r == "/")
        || trimmed.strip_prefix(bp_no_slash).map_or(false, |r| r == "/")
    {
        return "/";
    }
    if let Some(rest) = trimmed.strip_prefix(bp) {
        if rest.starts_with('/') {
            return rest;
        }
    }
    if let Some(rest) = trimmed.strip_prefix(bp_no_slash) {
        if let Some(after_slash) = rest.strip_prefix('/') {
            return after_slash;
        }
    }
    route_or_path
}

pub fn strip_base_path(route_or_path: &str) -> &str {
    let bp = get_base_path();
    strip_base_path_with(route_or_path, &bp)
}

pub fn get_site_url() -> String {
    let cfg = get_cached_app_config();
    let s = cfg.site_url.trim();
    if s.is_empty() {
        "".to_string()
    } else {
        s.trim_end_matches('/').to_string()
    }
}

pub fn get_error_route(status_code: u16) -> Option<String> {
    let cfg = get_cached_app_config();
    let code_str = status_code.to_string();
    if let Some(r) = cfg.errors.get(&code_str) {
        return Some(r.clone());
    }
    if let Some(r) = cfg.errors.get("default") {
        return Some(r.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unified_app_config_deserialization() {
        let json_str = r#"{
            "name": "search_app",
            "version": "2.0.0",
            "server": {
                "host": "127.0.0.1",
                "port": 9090,
                "pid_file": ".custom.pid",
                "compression_dictionary": false
            },
            "framework_styles": {
                "color_scheme": false,
                "reset": false,
                "tokens": false,
                "base": true,
                "components": false,
                "inline": "always"
            },
            "framework_scripts": {
                "inline": "never"
            },
            "app_styles": {
                "tokens": "styles/search_tokens.json",
                "global_styles": ["styles/search.css"]
            },
            "web": {
                "head": {
                    "open_graph": false,
                    "twitter": false,
                    "canonical": false,
                    "favicons": false
                }
            }
        }"#;

        let app_cfg: AppConfig =
            serde_json::from_str(json_str).expect("Failed to deserialize AppConfig");
        assert_eq!(app_cfg.name, "search_app");
        assert_eq!(app_cfg.version, Some("2.0.0".to_string()));
        assert_eq!(app_cfg.server.host, "127.0.0.1");
        assert_eq!(app_cfg.server.port, 9090);
        assert_eq!(app_cfg.server.pid_file, ".custom.pid");
        assert!(!app_cfg.server.compression_dictionary);

        assert!(!app_cfg.framework_styles.color_scheme);
        assert!(!app_cfg.framework_styles.reset);
        assert!(!app_cfg.framework_styles.tokens);
        assert!(app_cfg.framework_styles.base);
        assert!(!app_cfg.framework_styles.components);
        assert_eq!(
            app_cfg.framework_styles.inline,
            aether_web_ssr::css::StyleInlineStrategy::Always
        );
        assert_eq!(
            app_cfg.framework_scripts.inline,
            aether_web_ssr::css::ScriptInlineStrategy::Never
        );

        assert_eq!(app_cfg.app_styles.tokens, Some("styles/search_tokens.json".to_string()));
        assert_eq!(app_cfg.app_styles.global_styles, vec!["styles/search.css"]);

        assert!(!app_cfg.web.head.open_graph);
        assert!(!app_cfg.web.head.twitter);
        assert!(!app_cfg.web.head.canonical);
        assert!(!app_cfg.web.head.favicons);

        // Verify ServerConfig deserializes the server block from the same unified JSON
        let server_cfg: ServerConfig =
            serde_json::from_str(json_str).expect("Failed to deserialize ServerConfig");
        assert_eq!(server_cfg.server.host, "127.0.0.1");
        assert_eq!(server_cfg.server.port, 9090);
        assert_eq!(server_cfg.server.pid_file, ".custom.pid");
        assert!(!server_cfg.server.compression_dictionary);
    }

    #[test]
    fn test_unified_app_config_defaults() {
        let json_str = r#"{
            "name": "default_app"
        }"#;

        let app_cfg: AppConfig =
            serde_json::from_str(json_str).expect("Failed to deserialize AppConfig");
        assert_eq!(app_cfg.name, "default_app");
        assert_eq!(app_cfg.server.host, "0.0.0.0");
        assert_eq!(app_cfg.server.port, 8080);
        assert!(!app_cfg.server.compression_dictionary);

        assert!(app_cfg.framework_styles.color_scheme);
        assert!(app_cfg.framework_styles.reset);
        assert!(app_cfg.framework_styles.tokens);
        assert!(app_cfg.framework_styles.base);
        assert!(app_cfg.framework_styles.components);
        assert_eq!(app_cfg.framework_styles.inline, aether_web_ssr::css::StyleInlineStrategy::Cold);
        assert_eq!(
            app_cfg.framework_scripts.inline,
            aether_web_ssr::css::ScriptInlineStrategy::Cold
        );

        assert!(app_cfg.web.head.open_graph);
        assert!(app_cfg.web.head.twitter);
        assert!(app_cfg.web.head.canonical);
        assert!(app_cfg.web.head.favicons);
        assert!(app_cfg.is_scripting_enabled());
        assert_eq!(app_cfg.get_compiler_profile(), CompilerProfile::Parity);
    }

    #[test]
    fn test_scripting_and_compiler_profile() {
        let json_disabled = r#"{
            "name": "lean_app",
            "compiler": {
                "profile": "strict"
            },
            "scripting": "disabled"
        }"#;
        let cfg: AppConfig = serde_json::from_str(json_disabled).expect("Failed to parse");
        assert!(!cfg.is_scripting_enabled());
        assert_eq!(cfg.get_compiler_profile(), CompilerProfile::Strict);

        let json_bool_false = r#"{
            "name": "lean_app_bool",
            "compiler": {
                "profile": "permissive"
            },
            "scripting": false
        }"#;
        let cfg_bool: AppConfig = serde_json::from_str(json_bool_false).expect("Failed to parse");
        assert!(!cfg_bool.is_scripting_enabled());
        assert_eq!(cfg_bool.get_compiler_profile(), CompilerProfile::Permissive);

        let json_default = r#"{ "name": "default_app" }"#;
        let cfg_def: AppConfig = serde_json::from_str(json_default).expect("Failed to parse");
        assert!(cfg_def.is_scripting_enabled());
        assert_eq!(cfg_def.get_compiler_profile(), CompilerProfile::Parity);
    }

    #[test]
    fn test_unified_plugin_configuration() {
        // 1. Boolean true shorthand in web.plugins (category-aware defaults)
        let json_bool = r#"{
            "name": "app_bool",
            "web": {
                "plugins": {
                    "react_bridge": true,
                    "spa": true
                }
            }
        }"#;
        let cfg_bool: AppConfig =
            serde_json::from_str(json_bool).expect("Failed to parse bool config");
        assert!(cfg_bool.is_plugin_enabled("react_bridge"));
        assert!(cfg_bool.is_plugin_enabled("spa"));
        assert!(!cfg_bool.is_plugin_enabled("forms"));
        let plugins_head = cfg_bool.get_plugins_head_config();
        let rb_details = plugins_head.get("react_bridge").expect("Expected react_bridge");
        assert_eq!(rb_details.load, "lazy");
        assert_eq!(rb_details.preload, "auto");
        // Imports come only from configuration: no library is implied.
        assert!(rb_details.imports.is_empty());
        let spa_details = plugins_head.get("spa").expect("Expected spa");
        assert_eq!(spa_details.load, "bundle");
        assert_eq!(spa_details.preload, "never");

        // 2. Detailed object configuration in web.plugins
        let json_obj = r#"{
            "name": "app_obj",
            "web": {
                "plugins": {
                    "react_bridge": {
                        "load": "lazy",
                        "preload": "eager",
                        "imports": {
                            "react": "https://esm.sh/react@19",
                            "react-dom": "https://esm.sh/react-dom@19/client",
                            "react-dom/client": "https://esm.sh/react-dom@19/client"
                        }
                    }
                }
            }
        }"#;
        let cfg_obj: AppConfig =
            serde_json::from_str(json_obj).expect("Failed to parse obj config");
        assert!(cfg_obj.is_plugin_enabled("react_bridge"));
        let rb_details2 = cfg_obj
            .get_plugins_head_config()
            .remove("react_bridge")
            .expect("Expected react_bridge");
        assert_eq!(rb_details2.preload, "eager");
        assert_eq!(
            rb_details2.imports.get("react").map(String::as_str),
            Some("https://esm.sh/react@19")
        );
        assert_eq!(
            rb_details2.imports.get("react-dom/client").map(String::as_str),
            Some("https://esm.sh/react-dom@19/client")
        );

        // 3. Single-string shorthands
        let json_shorthands = r#"{
            "name": "app_shorthands",
            "web": {
                "plugins": {
                    "overlays": "eager",
                    "media": "never",
                    "gestures": "lazy",
                    "spa": "bundle",
                    "offline": "off"
                }
            }
        }"#;
        let cfg_short: AppConfig =
            serde_json::from_str(json_shorthands).expect("Failed to parse shorthands");
        assert!(cfg_short.is_plugin_enabled("overlays"));
        assert!(cfg_short.is_plugin_enabled("media"));
        assert!(cfg_short.is_plugin_enabled("gestures"));
        assert!(cfg_short.is_plugin_enabled("spa"));
        assert!(!cfg_short.is_plugin_enabled("offline"));
        let short_head = cfg_short.get_plugins_head_config();
        assert_eq!(short_head.get("overlays").unwrap().load, "lazy");
        assert_eq!(short_head.get("overlays").unwrap().preload, "eager");
        assert!(short_head.get("overlays").unwrap().imports.is_empty());
        assert_eq!(short_head.get("media").unwrap().preload, "never");
        assert_eq!(short_head.get("spa").unwrap().load, "bundle");

        // 4. Disabled explicitly
        let json_disabled = r#"{
            "name": "app_disabled",
            "web": {
                "plugins": {
                    "react_bridge": false
                }
            }
        }"#;
        let cfg_dis: AppConfig =
            serde_json::from_str(json_disabled).expect("Failed to parse disabled config");
        assert!(!cfg_dis.is_plugin_enabled("react_bridge"));
        assert!(!cfg_dis.get_plugins_head_config().contains_key("react_bridge"));
    }

    /// `true` for a lazy-chunk plugin (canvas2d) loads it lazily, as the runtime never
    /// bundles it; a load mode the plugin doesn't have is an error, not a guess.
    #[test]
    fn test_lazy_chunk_plugins_load_lazily() {
        let json = r#"{"name": "a",
            "web": {"plugins": {"canvas2d": true, "svg_motion": "lazy", "state": true,
                                "i18n": "eager", "gestures": false}}}"#;
        let cfg: AppConfig = serde_json::from_str(json).expect("config");
        let head = cfg.get_plugins_head_config();
        let canvas = head.get("canvas2d").expect("canvas2d");
        assert_eq!((canvas.load.as_str(), canvas.preload.as_str()), ("lazy", "auto"));
        assert_eq!(head.get("state").unwrap().load, "bundle");
        assert!(!head.contains_key("gestures"));
        assert_eq!(head.get("i18n").unwrap().load, "lazy");
        // Same plan as the runtime builder and the bundler resolve.
        let shared = aether_runtime_plan::resolve(
            &serde_json::from_str(json).unwrap(),
            aether_runtime_plan::Mode::Production,
            "aether_app_config.json",
        )
        .unwrap();
        assert_eq!(head, shared.head);

        let bad: AppConfig =
            serde_json::from_str(r#"{"web": {"plugins": {"sse": "lazy"}}}"#).expect("config");
        let err = bad.runtime_plan(aether_runtime_plan::Mode::Production).unwrap_err();
        assert!(err.to_string().contains("web.plugins.sse: \"lazy\" is not available"), "{err}");
        assert!(bad.get_plugins_head_config().is_empty());
    }

    #[test]
    fn test_web_grpc_endpoint_enables_lazy_grpc_plugin() {
        let parse = |json: &str| -> AppConfig { serde_json::from_str(json).expect("config") };
        let head = parse(r#"{"name": "a", "endpoints": {"routes": {"/n/*": {"web": "grpc"}}}}"#)
            .get_plugins_head_config();
        let grpc = head.get("grpc").expect("grpc plugin enabled by a web gRPC endpoint");
        assert_eq!(grpc.load, "lazy");
        assert_eq!(grpc.preload, "auto");

        // Mobile-only gRPC and plain HTTP leave the chunk out.
        for json in
            [r#"{"name": "a", "endpoints": {"default": {"mobile": "grpc"}}}"#, r#"{"name": "a"}"#]
        {
            assert!(!parse(json).get_plugins_head_config().contains_key("grpc"), "{json}");
        }

        // Turning it off while an endpoint needs it is an error.
        let off = parse(
            r#"{"name": "a", "endpoints": {"default": {"web": "grpc"}},
                "web": {"plugins": {"grpc": false}}}"#,
        );
        let err = off.runtime_plan(aether_runtime_plan::Mode::Production).unwrap_err();
        assert!(
            err.to_string().contains("web.plugins.grpc is false, but an endpoint uses"),
            "{err}"
        );
        let eager = parse(
            r#"{"name": "a", "endpoints": {"default": {"web": "grpc"}},
                "web": {"plugins": {"grpc": "eager"}}}"#,
        );
        assert_eq!(eager.get_plugins_head_config().get("grpc").unwrap().preload, "eager");
    }

    #[test]
    fn test_aetherux_base_path_and_default_route_normalization() {
        let json_str = r#"{
            "name": "aetherux",
            "base_path": "/_aether",
            "default_route": "/",
            "markdown_mounts": [
                {
                    "path": "../../docs",
                    "route": "/docs",
                    "home_route": "/index"
                }
            ],
            "sandbox": {
                "trusted_routes": ["studio", "studio/*"]
            }
        }"#;
        let mut cfg: AppConfig = serde_json::from_str(json_str).expect("Failed to parse config");
        cfg.normalize_base_path();
        assert_eq!(cfg.base_path, "/_aether");
        assert_eq!(cfg.default_route, "/");
        assert!(cfg.is_route_trusted("studio"));
        assert!(cfg.is_route_trusted("_aether/studio"));
        assert!(cfg.is_route_trusted("docs/quickstart"));
        assert!(cfg.is_route_trusted("_aether/docs/quickstart"));
        assert!(!cfg.is_route_trusted("docsx"));
        let mount = cfg.markdown_mounts.first().expect("Expected markdown mount");
        assert_eq!(mount.get("route").and_then(|v| v.as_str()), Some("/docs"));
        assert_eq!(mount.get("home_route").and_then(|v| v.as_str()), Some("/index"));
        assert_eq!(strip_base_path_with("/_aether/index.tsx", "/_aether"), "/index.tsx");
        assert_eq!(strip_base_path_with("_aether/index.tsx", "/_aether"), "index.tsx");
        assert_eq!(strip_base_path_with("/_aether", "/_aether"), "/");

        let tmp = std::env::temp_dir()
            .join(format!("aether_server_md_mount_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let src_docs = tmp.join("src/docs");
        std::fs::create_dir_all(&src_docs).unwrap();
        std::fs::write(src_docs.join("index.md"), "# Index").unwrap();
        std::fs::write(src_docs.join("quickstart.md"), "# Quickstart").unwrap();
        cfg.base_dir = tmp.clone();
        cfg.markdown_mounts = vec![serde_json::json!({
            "dir": "docs",
            "route": "/docs",
            "home_route": "/index"
        })];
        for req in ["/docs", "/_aether/docs"] {
            let (_, _, canonical) =
                crate::handlers::resolve_markdown_mount_file(&cfg, &tmp, &tmp.join("src"), req)
                    .unwrap_or_else(|| panic!("expected {req} to resolve"));
            assert_eq!(canonical, "/docs");
        }
        for req in ["/docs/quickstart", "/_aether/docs/quickstart"] {
            let (_, _, canonical) =
                crate::handlers::resolve_markdown_mount_file(&cfg, &tmp, &tmp.join("src"), req)
                    .unwrap_or_else(|| panic!("expected {req} to resolve"));
            assert_eq!(canonical, "/docs/quickstart");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_app_policy_check_matches_the_bundler() {
        let ok = serde_json::json!({
            "app_kind": "dev_host",
            "sandbox": { "external_routes": { "allow": ["*"], "trust": "per_origin" } }
        });
        assert!(check_app_policy(&ok).is_ok());
        assert!(check_app_policy(&serde_json::json!({})).is_ok());
        let not_a_dev_host = serde_json::json!({
            "sandbox": { "external_routes": { "allow": ["*"], "trust": "per_origin" } }
        });
        assert!(check_app_policy(&not_a_dev_host).is_err());
    }
}
