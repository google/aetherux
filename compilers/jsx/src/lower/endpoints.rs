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

//! Server action endpoint transports: reads `endpoints` from
//! `aether_app_config.json` (found the way `lower/i18n.rs` finds it) and
//! stamps each `ServerActionParams` with what its URL resolves to
//! (`mobile_transport`, `web_transport`, `grpc_path`, `endpoint_origin`,
//! `timeout_ms`, `auth`). Resolution itself is `aether_common::endpoints`, which the
//! Kotlin compiler mirrors.
//!
//! Findings:
//! - AE2108 (error): the URL is neither a `/` path nor an absolute `http(s)://` URL. Nothing serves
//!   bare action names.
//! - AE2109 (error, once per compile): the `endpoints` section is malformed. Actions then resolve
//!   as if it were absent (HTTP+JSON).
//! - AE2110 (error): the URL resolves to gRPC with a `multipart/form-data` body (files cannot
//!   travel in `FormData`).
//! - AE2112 (warning): `<form action>` / `formAction` names a URL that resolves to gRPC on web. The
//!   attribute is dropped, since a browser cannot post a form to a gRPC endpoint.

use super::*;
use aether_common::endpoints::{
    is_valid_action_url, EndpointAuth, EndpointsConfig, EndpointsConfigError, ResolvedEndpoint,
    Transport,
};
use layout_rust_proto::{
    ActionTransport, EndpointAuth as ProtoEndpointAuth, FormEncType, ServerActionParams,
};
use std::ffi::OsStr;

/// The `endpoints` section a compile resolves against, read on first use.
#[derive(Default)]
pub(crate) struct EndpointsState {
    loaded: bool,
    config: EndpointsConfig,
    /// The `aether_app_config.json` the section came from (for AE2109).
    config_path: String,
    /// Why the section was rejected, until AE2109 has been reported.
    error: Option<EndpointsConfigError>,
}

const ENDPOINTS_EXPLANATION: &str = "Server actions reach the developer's own endpoints. The \
`endpoints` section of `aether_app_config.json` picks the transport per URL: `\"http\"` (JSON \
over HTTP POST, the default) or `\"grpc\"` (`AetherActionService.SubmitAction` in \
`protocol/action_service.proto`, or a configured `grpc_service` / `grpc_method`). Routes \
match exact paths first, then the longest `*` prefix, then `default`.";

static DISK_ENDPOINTS_CACHE: std::sync::OnceLock<
    std::sync::Mutex<
        std::collections::HashMap<
            Vec<std::path::PathBuf>,
            Option<(String, Result<EndpointsConfig, EndpointsConfigError>)>,
        >,
    >,
> = std::sync::OnceLock::new();

/// The parsed `aether_app_config.json` (with the path it came from) the
/// directories in the key resolve to: read and parsed once per process, then
/// shared by every reader -- `endpoints`, `i18n`, the `web.plugins` check.
/// `None` when no directory holds a readable, well-formed one.
type AppConfig = Option<(String, std::sync::Arc<serde_json::Value>)>;

static APP_CONFIG_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<Vec<std::path::PathBuf>, AppConfig>>,
> = std::sync::OnceLock::new();

fn read_app_config(dir: &std::path::Path) -> AppConfig {
    let path = dir.join("aether_app_config.json");
    let raw = std::fs::read_to_string(&path).ok()?;
    let config: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some((path.to_string_lossy().to_string(), std::sync::Arc::new(config)))
}

impl<'a> Lowerer<'a> {
    fn ensure_endpoints_loaded(&mut self) {
        if self.endpoints.loaded {
            return;
        }
        self.endpoints.loaded = true;
        let root_dirs = self.app_config_root_dirs();
        let cache = DISK_ENDPOINTS_CACHE
            .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        let cached =
            if let Ok(guard) = cache.lock() { guard.get(&root_dirs).cloned() } else { None };
        let found = match cached {
            Some(entry) => entry,
            None => {
                let res = self
                    .app_config()
                    .map(|(path, config)| (path, EndpointsConfig::from_app_config(&config)));
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(root_dirs, res.clone());
                }
                res
            }
        };
        if let Some((path, parsed)) = found {
            self.endpoints.config_path = path;
            match parsed {
                Ok(config) => self.endpoints.config = config,
                Err(err) => self.endpoints.error = Some(err),
            }
        }
    }

    fn endpoint_diagnostic(
        &mut self,
        code: DiagnosticCode,
        error: bool,
        message: String,
        span: Span,
    ) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = if error {
            AetherDiagnostic::error_code(code, message, file)
        } else {
            AetherDiagnostic::warning_code(code, message, file)
        };
        let diag =
            diag.with_explanation(ENDPOINTS_EXPLANATION).with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.push_diagnostic_once(diag);
    }

    /// Validates a server action's static `url` and stamps the transport it
    /// resolves to into `sap` (whose `enc_type` is already set from the
    /// options). `None` drops the command: AE2108 / AE2110 were reported.
    pub(super) fn stamp_endpoint_transport(
        &mut self,
        sap: &mut ServerActionParams,
        url: &str,
        span: Span,
    ) -> Option<()> {
        if !is_valid_action_url(url) {
            self.endpoint_diagnostic(
                DiagnosticCode::ServerActionUrlNotAPath,
                true,
                format!("The server-action URL `{url}` is not a path: write the endpoint's path (`/api/{url}`) or an absolute `https://` URL. Nothing on the server maps a bare action name to a handler."),
                span,
            );
            return None;
        }
        self.ensure_endpoints_loaded();
        if let Some(err) = self.endpoints.error.take() {
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::InvalidEndpointsConfig,
                format!(
                    "{err} ({}); server actions fall back to HTTP+JSON until it is fixed.",
                    err.kind.as_str()
                ),
                self.endpoints.config_path.clone(),
            )
            .with_explanation(ENDPOINTS_EXPLANATION);
            self.push_diagnostic_once(diag);
        }
        let resolved = self.endpoints.config.resolve(url);
        if resolved.uses_grpc() && sap.enc_type() == FormEncType::Multipart {
            self.report_multipart_grpc(url, span);
            return None;
        }
        stamp_resolved(sap, &resolved);
        Some(())
    }

    /// Stamps `endpoints` transport defaults (or a static template-literal
    /// prefix match) onto a `ServerActionParams` whose URL is computed at
    /// runtime (`url_expr`).
    pub(super) fn stamp_dynamic_endpoint_transport(
        &mut self,
        sap: &mut ServerActionParams,
        url_expr: &'a Expression<'a>,
    ) -> Option<()> {
        self.ensure_endpoints_loaded();
        if let Some(err) = self.endpoints.error.take() {
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::InvalidEndpointsConfig,
                format!(
                    "{err} ({}); server actions fall back to HTTP+JSON until it is fixed.",
                    err.kind.as_str()
                ),
                self.endpoints.config_path.clone(),
            )
            .with_explanation(ENDPOINTS_EXPLANATION);
            self.push_diagnostic_once(diag);
        }
        let prefix = match url_expr.get_inner_expression() {
            Expression::TemplateLiteral(tpl) => tpl
                .quasis
                .first()
                .and_then(|q| q.value.cooked.as_deref().or(Some(q.value.raw.as_str())))
                .filter(|s| is_valid_action_url(s))
                .unwrap_or("/"),
            _ => "/",
        };
        let resolved = self.endpoints.config.resolve(prefix);
        if resolved.uses_grpc() && sap.enc_type() == FormEncType::Multipart {
            self.report_multipart_grpc(prefix, url_expr.span());
            return None;
        }
        stamp_resolved(sap, &resolved);
        Some(())
    }

    fn report_multipart_grpc(&mut self, url: &str, span: Span) {
        self.endpoint_diagnostic(
            DiagnosticCode::UnsupportedEndpointTransport,
            true,
            format!("`{url}` resolves to gRPC in `endpoints`, but its body is `multipart/form-data`, which gRPC's `FormData` cannot carry: route file uploads to an `\"http\"` endpoint."),
            span,
        );
    }

    /// Whether `<form action>` / `<button formAction>` may be emitted as
    /// written. A URL that resolves to `"web": "grpc"` may not: a browser
    /// posts a form natively as `application/x-www-form-urlencoded`, which no
    /// gRPC endpoint accepts. Reports AE2112 (a warning) and returns false so
    /// the attribute is dropped; the form still submits through its
    /// `onSubmit` server action, with JavaScript.
    pub(super) fn form_action_allowed(&mut self, name: &str, url: &str, span_start: u32) -> bool {
        if !is_valid_action_url(url) {
            return true;
        }
        self.ensure_endpoints_loaded();
        if self.endpoints.config.resolve(url).web != Transport::Grpc {
            return true;
        }
        let span = Span::new(span_start, span_start.saturating_add(name.len() as u32));
        self.endpoint_diagnostic(
            DiagnosticCode::WebGrpcFormAction,
            false,
            format!("`{name}=\"{url}\"` resolves to `\"web\": \"grpc\"` in `endpoints`, and a browser cannot post a form to a gRPC endpoint, so the attribute is dropped: the form submits only through its `onSubmit` server action, which needs JavaScript. Point `{name}` at an `\"http\"` endpoint to keep the no-JavaScript fallback."),
            span,
        );
        false
    }

    /// [`propagate_form_enc_type`] for a host element, plus the check that
    /// needs the propagated encoding: AE2110 for a gRPC action that inherited
    /// `multipart/form-data`.
    pub(super) fn finish_form_enc_type(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        for url in propagate_form_enc_type(node) {
            self.report_multipart_grpc(&url, elem.opening_element.span);
        }
    }

    /// Emits `AE2117` (warning, once per screen) when `useAuth()` or
    /// `Aether.auth.*` is used in an app whose `aether_app_config.json` exists
    /// without an `"auth"` section.
    pub(super) fn check_auth_app_config(&mut self, span: Span) {
        let Some((_, config)) = self.app_config() else {
            return;
        };
        if config.get("auth").is_some() {
            return;
        }
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::AuthWithoutAppConfig,
            "`useAuth()` / `Aether.auth.*` is used, but `aether_app_config.json` has no `\"auth\"` section; configure `\"auth\"` (for example `{\"mode\": \"session\"}` or `{\"mode\": \"bearer\", \"origins\": [...]}`) so clients attach credentials and enforce auth origin policy.".to_string(),
            file,
        )
        .with_explanation(
            "Auth hooks and commands rely on the app's `\"auth\"` configuration in `aether_app_config.json` to configure credential attachment (`cookie`, `bearer`, or `session`) and allowed origin allowlists (`origins`).",
        )
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.push_diagnostic_once(diag);
    }

    /// Emits `AE2118` (warning, once per screen) when `useNotifications()`,
    /// `Aether.notifications.*`, or `onNotification` is used in an app whose
    /// `aether_app_config.json` exists without enabling `"notifications"`.
    pub(super) fn check_notifications_app_config(&mut self, span: Span) {
        let Some((_, config)) = self.app_config() else {
            return;
        };
        let dev_host =
            config.get("app_kind").and_then(serde_json::Value::as_str) == Some("dev_host");
        let enabled = !dev_host
            && match config.get("notifications") {
                Some(serde_json::Value::Bool(true)) => true,
                Some(serde_json::Value::Object(obj)) => {
                    obj.get("enabled").and_then(serde_json::Value::as_bool) != Some(false)
                }
                _ => false,
            };
        if enabled
            || self
                .sink
                .diagnostics()
                .iter()
                .any(|d| d.code == DiagnosticCode::NotificationsWithoutAppConfig.as_str())
        {
            return;
        }
        let file = self.walk.file_path.to_string_lossy().to_string();
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::NotificationsWithoutAppConfig,
            "`useNotifications()`, `Aether.notifications.*`, or `onNotification` is used, but `aether_app_config.json` does not enable `\"notifications\"`; add `\"notifications\": true` (or a `\"notifications\"` policy object) so clients configure push transports and registration endpoints.".to_string(),
            file,
        )
        .with_explanation(
            "Push notification hooks, commands, and foreground `onNotification` handlers rely on `\"notifications\"` in `aether_app_config.json` to provision platform push entitlements, Android channels, web VAPID/service-worker assets, and `/_aether/api/v1/push/*` registration endpoints.",
        )
        .with_span(self.resolve_source_span(
            span.start as usize,
            span.end.saturating_sub(span.start) as usize,
        ));
        self.push_diagnostic_once(diag);
    }

    /// The app's `aether_app_config.json`, parsed, with its path: the first
    /// of [`Self::app_config_root_dirs`] that holds one. Read from disk once
    /// per process for a given set of directories.
    pub(super) fn app_config(&self) -> AppConfig {
        let root_dirs = self.app_config_root_dirs();
        let cache = APP_CONFIG_CACHE
            .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(found) = guard.get(&root_dirs) {
                return found.clone();
            }
        }
        let found = root_dirs.iter().find_map(|d| read_app_config(d));
        if let Ok(mut guard) = cache.lock() {
            guard.insert(root_dirs, found.clone());
        }
        found
    }

    /// The directories `aether_app_config.json` is looked for in, in order:
    /// the resolve directory (and its parent when it is `src/`), then the
    /// import root (likewise).
    pub(super) fn app_config_root_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut root_dirs = Vec::new();
        let mut push_unique = |p: std::path::PathBuf| {
            if !root_dirs.contains(&p) {
                root_dirs.push(p);
            }
        };
        let mut push_with_parent = |dir: &std::path::Path| {
            push_unique(dir.to_path_buf());
            if dir.file_name() == Some(OsStr::new("src")) {
                if let Some(parent) = dir.parent() {
                    push_unique(parent.to_path_buf());
                }
            }
        };
        if let Some(ref resolve_dir) = self.opts.resolve_dir {
            push_with_parent(resolve_dir);
        }
        push_with_parent(&self.graph.import_root);
        root_dirs
    }
}

/// Writes what a URL resolved to into `sap`, leaving defaults unset so payloads
/// stay byte-identical for apps that configure nothing.
fn stamp_resolved(sap: &mut ServerActionParams, resolved: &ResolvedEndpoint) {
    if resolved.mobile == Transport::Grpc {
        sap.set_mobile_transport(ActionTransport::Grpc);
    }
    if resolved.web == Transport::Grpc {
        sap.set_web_transport(ActionTransport::Grpc);
    }
    if resolved.uses_grpc() {
        sap.set_grpc_path(resolved.grpc_path.as_str());
    }
    if !resolved.endpoint_origin.is_empty() {
        sap.set_endpoint_origin(resolved.endpoint_origin.as_str());
    }
    if resolved.timeout_ms > 0 {
        sap.set_timeout_ms(resolved.timeout_ms);
    }
    match resolved.auth {
        EndpointAuth::None => {}
        EndpointAuth::Cookie => sap.set_auth(ProtoEndpointAuth::Cookie),
        EndpointAuth::Bearer => sap.set_auth(ProtoEndpointAuth::Bearer),
        EndpointAuth::Session => sap.set_auth(ProtoEndpointAuth::Session),
    }
}
