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

//! The response for a route that failed to resolve: the debug screen in development, the app's
//! error route (or a plain error page) in production.

use super::*;

/// Answers a layout request whose resolution failed with `e`. In development the page is the
/// debug screen listing the compile's findings (protobuf for native clients, HTML otherwise) and
/// the findings are written next to the route's output; in production it is the app's 500 or
/// error route, else a plain error page. `theme_hints` are the query, cookie and
/// `Sec-CH-Prefers-Color-Scheme` themes, in that order of precedence.
#[allow(clippy::too_many_arguments)]
pub(super) fn layout_error_response(
    e: crate::jit::LayoutError,
    state: &ServerState,
    route_clean: &str,
    headers: &HeaderMap,
    query: &LayoutQuery,
    profile_str: &'static str,
    wants_pb: bool,
    native_assets_req: Option<&crate::handlers::native_assets::NativeAssetRequest>,
    advertise_dict: bool,
    theme_hints: [Option<&str>; 3],
) -> axum::response::Response {
    let [query_theme, cookie_theme, header_theme] = theme_hints;
    let trace_id = format!(
        "ae_trace_{:016x}",
        aether_web_ssr::fnv1a_hash_bytes(
            format!("{}_{:?}", route_clean, std::time::SystemTime::now()).as_bytes()
        )
    );
    let app_cfg = crate::config::get_cached_app_config();
    let is_route_trusted = app_cfg.is_route_trusted(route_clean);

    if state.mode == "development" {
        let src_root = state.project_root.join(&state.config.routing.src_dir);
        let resolved_source = crate::handlers::resolve_route_to_source_file(&src_root, route_clean);
        // No source file and no compile findings: the route does not exist. Say so (404) instead
        // of reporting a compile failure in an invented `src/<route>.tsx`.
        let route_missing = resolved_source.is_none() && e.diagnostics.is_empty();
        let source_file_rel = match resolved_source {
            Some(resolved) => format!("src/{}", resolved.rel_path.trim_start_matches('/')),
            None => format!("src/{}", route_clean.trim_start_matches('/')),
        };
        let error_status = if route_missing {
            axum::http::StatusCode::NOT_FOUND
        } else {
            axum::http::StatusCode::INTERNAL_SERVER_ERROR
        };

        // The findings of the compile that failed. A failure that
        // was not a compile failure (a missing route, the Kotlin
        // daemon, ...) has none, and is shown as its message.
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        for d in &e.diagnostics {
            sink.push(d.clone());
        }
        if sink.is_empty() {
            let title = if route_missing { "Route Not Found" } else { "Compilation Failure" };
            let mut diag = aether_web_ssr::AetherDiagnostic::error(
                "AE1000",
                title,
                e.message.as_str(),
                source_file_rel.as_str(),
            );
            if route_missing {
                diag = diag.with_suggested_fix(format!(
                    "No source file matches `{route_clean}`. A relative link resolves against the current page's folder (`01_lesson` from `/swiftui/00_hub` is `/swiftui/01_lesson`); check the path, or create the route's .tsx, .kt, .swift, .dart, or .md file."
                ));
            }
            sink.push(diag);
        }

        if state.mode == "development" && !sink.is_empty() {
            let clean_stem = route_clean.trim_start_matches('/').to_string();
            let summary_json = sink.to_summary_json(&source_file_rel, route_clean);
            let dist_dirs = vec![
                state.project_root.join(&state.config.routing.dist_dir),
                state.project_root.join(".cache/upb"),
            ];
            tokio::spawn(async move {
                if let Ok(json_str) = serde_json::to_string_pretty(&summary_json) {
                    for dist in dist_dirs {
                        let diag_path = dist.join(format!("{}.diagnostics.json", clean_stem));
                        if let Some(parent) = diag_path.parent() {
                            let _ = tokio::fs::create_dir_all(parent).await;
                        }
                        let _ = tokio::fs::write(&diag_path, &json_str).await;
                    }
                }
            });
        }

        let is_embedded =
            query.embedded.as_deref().map(|s| s == "true" || s == "1").unwrap_or(false)
                || headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) == Some("iframe");

        let (err_layout_resp, err_code, err_file) = crate::jit::build_debug_layout_response(
            &state,
            &source_file_rel,
            route_clean,
            &sink,
            profile_str,
            is_embedded,
        );

        let mut err_headers = HeaderMap::with_capacity(12);
        err_headers
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache, no-store, must-revalidate"));
        err_headers.insert(PRAGMA, HeaderValue::from_static("no-cache"));
        err_headers.insert(EXPIRES, HeaderValue::from_static("0"));
        err_headers
            .insert(HeaderName::from_static("x-aether-error"), HeaderValue::from_static("1"));
        err_headers.insert(
            HeaderName::from_static("x-aether-profile"),
            HeaderValue::from_static(profile_str),
        );
        if let Ok(v) = HeaderValue::from_str(&err_file) {
            err_headers.insert(HeaderName::from_static("x-aether-error-file"), v);
        }
        if let Ok(v) = HeaderValue::from_str(&err_code) {
            err_headers.insert(HeaderName::from_static("x-aether-error-code"), v);
        }
        insert_trust_header(&mut err_headers, is_route_trusted);

        if wants_pb {
            let mut err_layout_resp = err_layout_resp;
            // The error page is a screen like any other: native clients get it linked.
            if let Some(ref native_req) = native_assets_req {
                let dist_root = state.project_root.join(&state.config.routing.dist_dir);
                crate::handlers::native_assets::finalize_native_response(
                    &mut err_layout_resp,
                    native_req,
                    &dist_root,
                );
            }
            let err_state = err_layout_resp.dynamic_state().to_vec();
            attach_native_state_delta(&mut err_layout_resp, &err_state);
            err_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
            let pb_bytes = err_layout_resp.serialize().unwrap_or_default();
            err_headers.insert(CONTENT_LENGTH, HeaderValue::from(pb_bytes.len()));
            return (error_status, err_headers, pb_bytes).into_response();
        } else {
            err_headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
            let (active_hash, active_url) = crate::jit::engine::resolve_styles_metadata();
            let css_hash_str = active_hash.unwrap_or_default();
            let global_style_url = active_url.unwrap_or_default();
            let state_json_str =
                std::str::from_utf8(err_layout_resp.dynamic_state()).unwrap_or("{}");
            let reg = state.atomic_registry.read().unwrap();
            let mut artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
                err_layout_resp.visual_tree(),
                route_clean,
                &global_style_url,
                &css_hash_str,
                state_json_str,
                true,
                &*reg,
                is_route_trusted,
            )
            .unwrap_or_default();
            apply_route_trust(&mut artifacts, is_route_trusted);
            crate::route_scripts::register(&artifacts.route, &artifacts.route_scripts);

            let loaded_css = if !css_hash_str.is_empty() {
                crate::jit::get_or_load_css_by_hash(&state, &css_hash_str)
                    .or_else(|| state.resolver.get_stylesheet_by_hash(&css_hash_str))
            } else {
                None
            };
            let css_content_str = loaded_css.as_deref().unwrap_or("").to_string();
            let (live_runtime_js, live_runtime_hash) = crate::jit::web::get_live_aetherux_runtime(
                &state.project_root,
                &state.config.routing.dist_dir,
                &state.runtime_cache,
            );
            let parsed_state: Option<serde_json::Value> = serde_json::from_str(state_json_str).ok();
            let page_theme = parsed_state.as_ref().and_then(|st| {
                st.get("sys.theme")
                    .and_then(|v| v.as_str())
                    .or_else(|| st.get("sys").and_then(|s| s.get("theme")).and_then(|v| v.as_str()))
            });
            let effective_theme_hint = query_theme
                .as_deref()
                .or_else(|| page_theme)
                .or_else(|| cookie_theme.as_deref())
                .or_else(|| header_theme.as_deref());
            let (chunk1, chunk2_engine, deferred_html_chunks, chunk2_tail) =
                crate::jit::web::build_web_html_chunks_from_artifacts(
                    &artifacts,
                    &css_content_str,
                    &css_hash_str,
                    state_json_str,
                    None,
                    true, // is_standalone_page = true
                    effective_theme_hint,
                    query.platform.as_deref(),
                    query.scale.as_deref(),
                    Some(&live_runtime_js),
                    Some(&live_runtime_hash),
                    state.mode == "development",
                    advertise_dict,
                );
            let chunk1 = if route_clean.trim_start_matches('/') == "studio" {
                chunk1.replace(
                    r#"<link rel="icon" href="/favicon.svg" type="image/svg+xml">"#,
                    r#"<link rel="icon" type="image/x-icon" href="/_aether/studio/images/favicon.ico">"#,
                )
            } else {
                chunk1
            };
            let mut body_bytes =
                Vec::with_capacity(chunk1.len() + chunk2_engine.len() + chunk2_tail.len() + 1024);
            body_bytes.extend_from_slice(chunk1.as_bytes());
            body_bytes.extend_from_slice(chunk2_engine.as_bytes());
            for d in &deferred_html_chunks {
                body_bytes.extend_from_slice(d.as_bytes());
            }
            body_bytes.extend_from_slice(chunk2_tail.as_bytes());
            err_headers.insert(CONTENT_LENGTH, HeaderValue::from(body_bytes.len()));
            return (error_status, err_headers, axum::body::Bytes::from(body_bytes))
                .into_response();
        }
    }

    // Production Mode
    aether_log!(
        "{}",
        serde_json::json!({
            "timestamp": chrono_iso_now(),
            "level": "ERROR",
            "event": "compiler_error",
            "trace_id": trace_id,
            "route": route_clean,
            "message": e.message,
        })
    );

    let mut prod_headers = HeaderMap::with_capacity(6);
    prod_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store, must-revalidate"));
    if let Ok(v) = HeaderValue::from_str(&trace_id) {
        prod_headers.insert(HeaderName::from_static("x-aether-error-id"), v);
    }

    let candidates = [app_cfg.get_prod_500_route(), app_cfg.get_prod_error_route()];

    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    for candidate in candidates.into_iter().flatten() {
        let clean_cand = candidate.trim_start_matches('/');
        let cand_pb = dist_root.join(format!("{}.pb", clean_cand));
        if cand_pb.exists() {
            if let Ok(pb_bytes) = std::fs::read(&cand_pb) {
                // The document served is the error route's, so the
                // decision is that route's, not the failed one's.
                let is_error_route_trusted = app_cfg.is_route_trusted(clean_cand);
                prod_headers
                    .insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
                insert_trust_header(&mut prod_headers, is_error_route_trusted);
                let reg = state.atomic_registry.read().unwrap();
                if let Ok(mut artifacts) =
                    aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
                        &pb_bytes,
                        clean_cand,
                        "",
                        "",
                        "{}",
                        false,
                        &*reg,
                        is_error_route_trusted,
                    )
                {
                    apply_route_trust(&mut artifacts, is_error_route_trusted);
                    return (
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        prod_headers,
                        artifacts.shell_root_html,
                    )
                        .into_response();
                }
            }
        }
    }

    let fallback_html = "<!DOCTYPE html><html><head><title>Error</title></head><body style=\"font-family:sans-serif;padding:48px;text-align:center;background:#0f172a;color:#f8fafc;\"><h1>Something went wrong</h1><p style=\"color:#94a3b8;\">An unexpected error occurred. Please try again later.</p></body></html>";
    prod_headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    insert_trust_header(&mut prod_headers, false);
    (axum::http::StatusCode::INTERNAL_SERVER_ERROR, prod_headers, fallback_html).into_response()
}
