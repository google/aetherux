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

//! Development endpoints: node metrics and on-demand compiles.

use super::*;

/// Development only: returns a route's authoritative protobuf `UIScreen`
/// `node_count` and `tree_depth` (along with `lfh` and `style_hash`) for
/// Aether Studio telemetry and `tools/testing/server_test.py`.
///
/// `GET /_aether/api/dev/node_metrics?route=<route>[&force_recompile=1][&profile=..]`
pub async fn handle_dev_node_metrics_request(
    headers: HeaderMap,
    Query(query): Query<LayoutQuery>,
    State(state): State<ServerState>,
) -> axum::response::Response {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let stripped_query_route = crate::config::strip_base_path(query.route.trim());
    let raw_trimmed = stripped_query_route.trim_start_matches('/');
    let has_explicit_source_ext = raw_trimmed.ends_with(".kt")
        || raw_trimmed.ends_with(".swift")
        || raw_trimmed.ends_with(".dart")
        || raw_trimmed.ends_with(".tsx")
        || raw_trimmed.ends_with(".md")
        || raw_trimmed.ends_with(".kts")
        || aether_a2ui_compiler::is_a2ui_source(raw_trimmed);
    let normalized = aether_web_ssr::route::normalize_canonical_route(stripped_query_route);
    let route = if has_explicit_source_ext {
        raw_trimmed.to_string()
    } else if normalized == "/" || normalized.is_empty() {
        let def = crate::config::get_default_route();
        let def_trimmed = def.trim_start_matches('/');
        if def_trimmed.is_empty() {
            "index".to_string()
        } else {
            def_trimmed.to_string()
        }
    } else {
        normalized.trim_start_matches('/').to_string()
    };
    let profile = query
        .profile
        .as_deref()
        .and_then(parse_compiler_profile_str)
        .or_else(|| parse_compiler_profile_cookie(&headers));
    let force_recompile =
        matches!(query.force_recompile.as_deref(), Some("true") | Some("1") | Some("on"));

    if !force_recompile && !has_explicit_source_ext && profile.is_none() {
        if let Ok(guard) = crate::jit::SCREEN_CACHE.read() {
            if let Some(ref map) = *guard {
                if let Some(cached_entry) =
                    map.get(&route).or_else(|| map.get(&format!("/{}", route)))
                {
                    let (node_count, tree_depth) = cached_entry
                        .precomputed_artifacts
                        .as_ref()
                        .filter(|art| art.node_count > 0)
                        .map(|art| (art.node_count, art.tree_depth))
                        .unwrap_or_else(|| {
                            aether_web_ssr::parse_upb_screen_from_bytes(
                                cached_entry.layout_response.visual_tree(),
                            )
                            .map(|s| aether_web_ssr::compute_upb_screen_node_metrics(&s.as_view()))
                            .unwrap_or((0, 0))
                        });
                    let style_hash = cached_entry.layout_response.styles_hash().to_string();
                    let mut body = serde_json::json!({
                        "route": format!("/{}", route),
                        "lfh": cached_entry.layout_response.lfh().to_string(),
                        "style_hash": style_hash,
                        "node_count": node_count,
                        "tree_depth": tree_depth,
                    });
                    if !style_hash.is_empty() {
                        body["style_url"] = serde_json::Value::String(format!(
                            "/_aether/styles/aether.{}.css",
                            style_hash
                        ));
                    }
                    let mut resp_headers = HeaderMap::with_capacity(2);
                    resp_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
                    return (axum::http::StatusCode::OK, resp_headers, Json(body)).into_response();
                }
            }
        }
    }

    let (_, live_user_data_json) =
        crate::dynamic_state::load_mock_data_for_route_entry(&state, &route);
    let active_studies = parse_experiment_header(&headers);
    let layout_resp = match resolve_layout_three_tier(
        &state,
        &route,
        None,
        &live_user_data_json,
        &active_studies,
        None,
        None,
        force_recompile,
        profile.or(Some(aether_web_ssr::CompilerProfile::Parity)),
    ) {
        Ok((layout_resp, ..)) => layout_resp,
        Err(e) => {
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "route": format!("/{}", route), "error": e.message })),
            )
                .into_response();
        }
    };
    let (node_count, tree_depth) =
        aether_web_ssr::parse_upb_screen_from_bytes(layout_resp.visual_tree())
            .map(|screen| aether_web_ssr::compute_upb_screen_node_metrics(&screen.as_view()))
            .unwrap_or((0, 0));
    let style_hash = layout_resp.styles_hash().to_string();
    let mut body = serde_json::json!({
        "route": format!("/{}", route),
        "lfh": layout_resp.lfh().to_string(),
        "style_hash": style_hash,
        "node_count": node_count,
        "tree_depth": tree_depth,
    });
    if !style_hash.is_empty() {
        body["style_url"] =
            serde_json::Value::String(format!("/_aether/styles/aether.{}.css", style_hash));
    }
    let mut resp_headers = HeaderMap::with_capacity(2);
    resp_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (axum::http::StatusCode::OK, resp_headers, Json(body)).into_response()
}

pub(super) fn chrono_iso_now() -> String {
    let now = std::time::SystemTime::now();
    let duration = now.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs();
    format!("{}-01-01T00:00:00Z", 1970 + secs / 31536000)
}

#[derive(Deserialize)]
pub struct CompileRequest {
    pub code: String,
    pub filename: String,
}

#[derive(Serialize)]
pub struct CompileResponse {
    pub root_id: String,
    pub script_module: String,
    pub hex_sequence: Vec<String>,
    pub template_id: String,
    pub layout_dependencies: Vec<String>,
    pub js_dependencies: Vec<String>,
    pub state_json: String,
    pub custom_css: String,
    pub transcode_latency_us: u64,
    pub compile_latency_us: u64,
    pub server_transposition_logs: Vec<String>,
}

pub async fn handle_compile_request(
    State(state): State<ServerState>,
    Json(payload): Json<CompileRequest>,
) -> impl IntoResponse {
    if state.mode != "development" {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "JIT compiler is disabled in production serving mode.",
        )
            .into_response();
    }

    let Some(rel_filename) =
        crate::handlers::sanitize_relative_path(&payload.filename).filter(|p| !p.as_os_str().is_empty())
    else {
        return (axum::http::StatusCode::BAD_REQUEST, "Invalid compile filename").into_response();
    };
    let layouts_root = get_source_root(&state);
    let abs_path = layouts_root.join(&rel_filename);
    let io_time = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));

    let resolver = HybridFileResolver {
        layouts_root,
        active_file_path: abs_path.clone(),
        active_file_content: payload.code.clone(),
        io_time_us: io_time,
        file_cache: state.file_cache.clone(),
    };

    let is_kotlin = payload.filename.ends_with(".kt");
    let is_swift = payload.filename.ends_with(".swift");
    let is_dart = payload.filename.ends_with(".dart");
    let tsx_screen = if is_kotlin {
        let app_cfg = crate::config::get_cached_app_config();
        if !app_cfg.kotlin_compiler.enabled {
            return (
                axum::http::StatusCode::BAD_REQUEST,
                "Kotlin compiler is disabled for this project. To compile Kotlin layouts (.kt), set \"kotlin_compiler\": { \"enabled\": true } in aether_app_config.json.".to_string(),
            )
                .into_response();
        }
        match crate::jit::kotlin::compile_kotlin_in_process(
            &payload.code,
            &abs_path,
            Some(&resolver.layouts_root),
            aether_web_ssr::CompilerProfile::Parity,
            true,
        ) {
            Ok((pb_bytes, _compile_latency_us)) => {
                match aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes) {
                    Ok(proto_screen) => proto_screen,
                    Err(e) => {
                        return (
                            axum::http::StatusCode::BAD_REQUEST,
                            format!("Failed to decode Kotlin compiler protobuf response: {:?}", e),
                        )
                            .into_response();
                    }
                }
            }
            Err(err_msg) => {
                return (axum::http::StatusCode::BAD_REQUEST, err_msg).into_response();
            }
        }
    } else if is_swift {
        match crate::jit::swift::compile_swift_in_process(
            &payload.code,
            &abs_path,
            Some(&resolver.layouts_root),
            aether_web_ssr::CompilerProfile::Parity,
            true,
        ) {
            Ok((pb_bytes, _compile_latency_us)) => {
                match aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes) {
                    Ok(proto_screen) => proto_screen,
                    Err(e) => {
                        return (
                            axum::http::StatusCode::BAD_REQUEST,
                            format!("Failed to decode SwiftUI compiler protobuf response: {:?}", e),
                        )
                            .into_response();
                    }
                }
            }
            Err(err_msg) => {
                return (axum::http::StatusCode::BAD_REQUEST, err_msg).into_response();
            }
        }
    } else if is_dart {
        match crate::jit::dart::compile_dart_in_process(
            &payload.code,
            &abs_path,
            Some(&resolver.layouts_root),
            aether_web_ssr::CompilerProfile::Parity,
            true,
        ) {
            Ok((pb_bytes, _compile_latency_us)) => {
                match aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes) {
                    Ok(proto_screen) => proto_screen,
                    Err(e) => {
                        return (
                            axum::http::StatusCode::BAD_REQUEST,
                            format!("Failed to decode Dart compiler protobuf response: {:?}", e),
                        )
                            .into_response();
                    }
                }
            }
            Err(err_msg) => {
                return (axum::http::StatusCode::BAD_REQUEST, err_msg).into_response();
            }
        }
    } else {
        let mock_val =
            crate::dynamic_state::load_mock_data_for_route_value(&state, &payload.filename);
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let app_cfg = crate::config::get_cached_app_config();
        let opts = aether_compiler::CompileOptions {
            profile: aether_compiler::CompilerProfile::Parity,
            scripting: true,
            trust: aether_compiler::Trust::Trusted,
            // The same source root the JIT compiles under: imports of the
            // edited file may not leave it (AE1061), whatever `filename` says.
            resolve_dir: Some(&resolver.layouts_root),
            initial_state: Some(&mock_val),
            component_libraries: &app_cfg.compiler.component_libraries,
        };
        let src = aether_compiler::Source::File { path: &abs_path };
        let pb_bytes = match aether_compiler::compile(src, &resolver, &opts, &mut sink) {
            Ok(b) => b,
            Err(e) => {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    format!("TSX Compile Error:\n{}", e.describe(&sink)),
                )
                    .into_response();
            }
        };
        match aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes) {
            Ok(s) => s,
            Err(e) => {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    format!("Failed to decode protobuf: {:?}", e),
                )
                    .into_response();
            }
        }
    };

    let initial_state_json = aether_web_ssr::extract_upb_screen_initial_state_json(&tsx_screen);
    let script_deps: Vec<String> = tsx_screen.script_urls().iter().map(|s| s.to_string()).collect();
    let response = CompileResponse {
        root_id: tsx_screen.root().id().to_string(),
        script_module: tsx_screen.script_module().to_string(),
        hex_sequence: Vec::new(),
        template_id: tsx_screen.screen_id().to_string(),
        layout_dependencies: Vec::new(),
        js_dependencies: script_deps,
        state_json: initial_state_json,
        custom_css: String::new(),
        transcode_latency_us: 0,
        compile_latency_us: 0,
        server_transposition_logs: Vec::new(),
    };

    (axum::http::StatusCode::OK, Json(response)).into_response()
}
