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

use crate::aether_log;
use crate::handlers::{resolve_confined_file, sanitize_relative_path, Query};
use aether_web_ssr::ProtoSerialize;
use axum::{extract::State, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::css;
use crate::dynamic_state::{load_mock_data_for_route, prune_empty_json_fields};
use crate::jit::{hash_bytes, resolve_layout_three_tier, HybridFileResolver, LayoutSourceType};
use crate::state::{parse_experiment_header, ServerState};
use aether_common::locale_direction::Direction;
use aether_web_ssr::constants::*;
use aether_web_ssr::{format_cache_status, format_cache_status_str, format_server_timing};
use axum::http::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE,
    COOKIE, ETAG, EXPIRES, IF_NONE_MATCH, PRAGMA, SET_COOKIE, USER_AGENT, VARY,
};

pub async fn handle_web_layout_request(
    headers: axum::http::HeaderMap,
    Query(query): Query<LayoutQuery>,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let t_req_start = std::time::Instant::now();
    aether_log!(
        "🌐 [Http Gateway Layout Request] Route='{}', Format={:?}, Platform={:?}, Theme={:?}, Recompile={:?}",
        query.route, query.format, query.platform, query.theme, query.force_recompile
    );

    let active_studies = parse_experiment_header(&headers);

    // Crawlers and no-JS clients never grow a windowed repeater, so they get
    // every row; everyone else gets the first window of each lazy list.
    let is_crawler_or_no_js = aether_web_ssr::is_crawler_or_no_js_request(
        headers.get(axum::http::header::USER_AGENT).and_then(|h| h.to_str().ok()),
        query.nojs.as_deref().map(|v| format!("nojs={v}")).as_deref(),
    );

    let (cookie_bundle_id, cookie_js_hash, cookie_css_hash) = parse_asset_cache_cookie(&headers);
    let cookie_profile = parse_compiler_profile_cookie(&headers);
    let resolved_profile = query
        .profile
        .as_deref()
        .and_then(parse_compiler_profile_str)
        .or(cookie_profile)
        .unwrap_or(aether_web_ssr::CompilerProfile::Parity);
    let profile_str = match resolved_profile {
        aether_web_ssr::CompilerProfile::Permissive => "permissive",
        aether_web_ssr::CompilerProfile::Parity => "parity",
        aether_web_ssr::CompilerProfile::Strict => "strict",
    };

    let app_cfg = crate::config::get_cached_app_config();
    // SPA fetches name the page by its public URL; a locale prefix in it
    // (`route=/es/docs`) selects the locale like `?lang=` and is stripped.
    let mut query = query;
    let mut url_prefixed = false;
    let stripped_for_locale = crate::config::strip_base_path(&query.route);
    let route_with_slash = if stripped_for_locale.starts_with('/') {
        stripped_for_locale.to_string()
    } else {
        format!("/{stripped_for_locale}")
    };
    if let Some((locale, rest)) =
        crate::locale_prefix::split_locale_prefix(&route_with_slash, &app_cfg.i18n)
    {
        query.route = rest.to_string();
        query.lang = Some(locale);
        url_prefixed = true;
    }
    let stripped_query_route = crate::config::strip_base_path(&query.route);
    let normalized = aether_web_ssr::route::normalize_canonical_route(stripped_query_route);
    let mut clean_route_stem = if normalized == "/" || normalized.is_empty() {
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
    let is_studio_route_initial =
        aether_common::route::is_studio_framework_route(&clean_route_stem);
    let mut auth_status_override: Option<axum::http::StatusCode> = None;
    let auth_seed_opt: Option<crate::auth::AuthStateSeed> = if !is_studio_route_initial {
        if let Some(authenticator) = crate::auth::resolve_authenticator(&state, &app_cfg) {
            match crate::auth::authenticate_for_route(
                authenticator.as_ref(),
                &headers,
                &app_cfg,
                &clean_route_stem,
            )
            .await
            {
                Ok(seed) => Some(seed),
                Err(crate::auth::AuthError::Unauthenticated(detail)) => {
                    // §22 rule 3: render `errors.401`, the login route, or
                    // `errors.default` (the first that resolves) with status
                    // 401 at the requested URL. Signing in re-requests the
                    // route, so the user lands where they were going.
                    let wants_pb_early =
                        wants_protobuf(query.format.as_deref(), &query.route, &headers);
                    let fallback_401 = if wants_pb_early {
                        None
                    } else {
                        app_cfg
                            .unauthenticated_route_candidates(&clean_route_stem)
                            .into_iter()
                            .find(|err_r| is_error_route_resolvable(&state, err_r))
                    };
                    if let Some(err_route) = fallback_401 {
                        clean_route_stem = err_route;
                        auth_status_override = Some(axum::http::StatusCode::UNAUTHORIZED);
                        Some(crate::auth::AuthStateSeed::from_principal(None))
                    } else {
                        return crate::auth::unauthenticated_response(&clean_route_stem, &detail);
                    }
                }
                Err(err) => {
                    return crate::auth::auth_error_response(&clean_route_stem, &err);
                }
            }
        } else {
            None
        }
    } else {
        None
    };
    let route_clean = clean_route_stem.as_str();
    let is_studio_route = aether_common::route::is_studio_framework_route(route_clean);
    let is_unlocalized_route = {
        let trimmed = route_clean.trim_start_matches('/');
        if is_studio_route
            || matches!(
                trimmed,
                "index"
                    | "_aether/index"
                    | "debug"
                    | "_aether/debug"
                    | "dev_menu"
                    | "_aether/dev_menu"
                    | "error"
                    | "_aether/error"
            )
        {
            true
        } else if let Some(stem) = trimmed
            .strip_prefix("compose/")
            .or_else(|| trimmed.strip_prefix("swiftui/"))
            .or_else(|| trimmed.strip_prefix("jsx/"))
            .or_else(|| trimmed.strip_prefix("flutter/"))
            .or_else(|| trimmed.strip_prefix("_aether/compose/"))
            .or_else(|| trimmed.strip_prefix("_aether/swiftui/"))
            .or_else(|| trimmed.strip_prefix("_aether/jsx/"))
            .or_else(|| trimmed.strip_prefix("_aether/flutter/"))
        {
            let b = stem.as_bytes();
            b.len() >= 3
                && b[2] == b'_'
                && ((b[0] == b'0' && b[1].is_ascii_digit())
                    || (b[0] == b'1' && (b'0'..=b'6').contains(&b[1])))
        } else {
            false
        }
    };
    if is_unlocalized_route {
        url_prefixed = false;
    }
    let (app_locale, app_dir) = if is_unlocalized_route {
        (app_cfg.i18n.default_locale.clone(), Direction::Ltr)
    } else {
        let negotiated = negotiate_request_locale(&headers, query.lang.as_deref(), &app_cfg.i18n);
        let (_, dir) =
            crate::negotiate::resolve_screen_locale_and_dir(&app_cfg.i18n, &negotiated, None, None);
        (negotiated, dir)
    };

    if wants_markdown(query.format.as_deref(), &headers) {
        let docs_src_root = get_source_root(&state);
        if let Some(md_bytes) = crate::docs_i18n::resolve_markdown_source_bytes(
            &app_cfg,
            &state.project_root,
            &docs_src_root,
            route_clean,
            &app_locale,
        ) {
            let etag_quoted = format!("\"md_{:016x}\"", aether_common::fnv1a_64(&md_bytes));
            let is_if_none_match = if_none_match_hits(&headers, &etag_quoted);
            let mut resp_headers = HeaderMap::with_capacity(8);
            resp_headers
                .insert(CONTENT_TYPE, HeaderValue::from_static("text/markdown; charset=utf-8"));
            if let Ok(val) = HeaderValue::from_str(&etag_quoted) {
                resp_headers.insert(ETAG, val);
            }
            let canonical_route_header = format!("/{}", route_clean.trim_start_matches('/'));
            if let Ok(val) = HeaderValue::from_str(&canonical_route_header) {
                resp_headers.insert(HEADER_NAME_X_AETHER_ROUTE.clone(), val);
            }
            insert_trust_header(&mut resp_headers, true);
            if !url_prefixed {
                insert_locale_vary_header(&mut resp_headers, &app_cfg);
            }
            resp_headers.append(axum::http::header::VARY, HeaderValue::from_static("Accept"));
            if is_if_none_match {
                return (axum::http::StatusCode::NOT_MODIFIED, resp_headers).into_response();
            }
            resp_headers.insert(CONTENT_LENGTH, HeaderValue::from(md_bytes.len()));
            return (axum::http::StatusCode::OK, resp_headers, md_bytes).into_response();
        }
    }

    // Layout hashes the client already holds, from two kinds of channel.
    // `If-None-Match` carries ETags this server minted (`"<lfh>-<build>"`,
    // see `layout_etag`); a hash is taken from it only when the tag names
    // the running build, so a payload cached from another build is neither
    // deduplicated against nor answered with a 304. `?lfh=` and
    // `X-Aether-LFH(s)` carry bare hashes (native clients, the runtime's
    // route and offline caches) and keep their meaning.
    fn push_unique_tag(tags: &mut Vec<String>, tag: &str) {
        let t = tag.trim().trim_matches('"');
        if !t.is_empty() && !tags.iter().any(|e| e == t) {
            tags.push(t.to_string());
        }
    }
    let os_hint = resolve_os(&headers, query.os.as_deref());
    let platform_hint = headers
        .get("sec-ch-ua-platform")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.trim_matches('"').to_lowercase())
        .or_else(|| {
            headers.get(axum::http::header::USER_AGENT).and_then(|h| h.to_str().ok()).and_then(
                |ua| {
                    if ua.contains("Android") {
                        Some("android".to_string())
                    } else if ua.contains("iPhone") || ua.contains("iPad") || ua.contains("iOS") {
                        Some("ios".to_string())
                    } else {
                        None
                    }
                },
            )
        })
        .or_else(|| query.platform.as_ref().map(|s| s.to_lowercase()));

    let wants_spa_format = wants_spa(query.format.as_deref(), &headers);
    let query_theme = query.theme.as_ref().map(|s| s.to_lowercase());
    let cookie_theme = headers
        .get(axum::http::header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|cookie_str| {
            for part in cookie_str.split(';') {
                let p = part.trim();
                if let Some(val) = p.strip_prefix("theme=") {
                    return Some(val.to_string());
                }
            }
            None
        });
    let header_theme = headers
        .get("sec-ch-prefers-color-scheme")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.trim_matches('"').to_lowercase());

    let theme_hint =
        query_theme.clone().or_else(|| cookie_theme.clone()).or_else(|| header_theme.clone());

    let mut etag_salt = layout_etag_salt(&state, wants_spa_format, &app_locale);
    if let Some(ref seed) = auth_seed_opt {
        etag_salt.push_str(&seed.etag_salt_fragment());
    }
    // A page is rendered for the request's theme, so a page validator names it: a 304 never
    // tells a client to keep a page rendered for another theme.
    if !wants_protobuf(query.format.as_deref(), &query.route, &headers) {
        if let Some(theme) = theme_hint.as_deref().filter(|t| !t.is_empty()) {
            etag_salt.push_str("-t");
            etag_salt.push_str(&aether_common::hash62_32(theme.as_bytes()));
        }
    }
    // A native client's protobuf drops the props of native views it didn't link
    // (`prune_unlinked_native_views`), so it varies by platform and client version.
    let native_client_version = headers
        .get("x-aether-client-version")
        .and_then(|h| h.to_str().ok())
        .or(query.client_version.as_deref())
        .map(str::to_string);
    let native_view_platform = platform_hint.clone().filter(|_| {
        wants_protobuf(query.format.as_deref(), &query.route, &headers)
            && crate::handlers::is_mobile_native_client(&headers, query.client.as_deref())
    });
    if let Some(ref platform) = native_view_platform {
        etag_salt.push_str(&crate::jit::web::native_view_etag_salt(
            platform,
            native_client_version.as_deref(),
        ));
    }
    let build_suffix = format!("-{}", etag_salt);
    let mut parsed_etags: Vec<String> = Vec::new();
    for inm_hdr in headers.get_all(IF_NONE_MATCH).iter().filter_map(|h| h.to_str().ok()) {
        for tag in inm_hdr.split(',') {
            let t = tag.trim().trim_start_matches("W/").trim_matches('"');
            if let Some(lfh) = t.strip_suffix(build_suffix.as_str()) {
                push_unique_tag(&mut parsed_etags, lfh);
            }
        }
    }
    if let Some(ref q_lfh) = query.lfh {
        push_unique_tag(&mut parsed_etags, q_lfh);
    }
    for name in ["x-aether-lfh", "x-aether-lfhs"] {
        for lfh_hdr in headers.get_all(name).iter().filter_map(|h| h.to_str().ok()) {
            for tag in lfh_hdr.split(',') {
                push_unique_tag(&mut parsed_etags, tag);
            }
        }
    }

    let client_bundle_id = parsed_etags
        .first()
        .filter(|t| t.starts_with("b_") || t.starts_with("bundle_"))
        .cloned()
        .or(cookie_bundle_id);

    let client_cached_lfh = parsed_etags
        .iter()
        .find(|t| !t.starts_with("b_") && !t.starts_with("bundle_"))
        .map(|s| s.as_str())
        .or_else(|| parsed_etags.first().map(|s| s.as_str()));

    let is_native = crate::handlers::is_mobile_native_client(&headers, query.client.as_deref());
    let native_assets_req = is_native.then(|| {
        crate::handlers::native_assets::NativeAssetRequest::from_headers(
            &headers,
            platform_hint.as_deref(),
        )
    });
    if let Some(req) = native_assets_req.as_ref().filter(|r| r.epoch_mismatch()) {
        return crate::handlers::native_assets::epoch_mismatch_response(req);
    }
    // Only a dictionary the server loaded (and so serves) is advertised.
    let advertise_dict = state.config.server.compression_dictionary
        && state.compression_dict.is_some()
        && !is_native
        && state.mode != "development";
    let wants_pb = wants_protobuf(query.format.as_deref(), &query.route, &headers);

    let cache_control_hdr =
        headers.get(axum::http::header::CACHE_CONTROL).and_then(|h| h.to_str().ok()).unwrap_or("");
    let is_no_cache =
        cache_control_hdr.contains("no-cache") || cache_control_hdr.contains("no-store");
    let cookie_force_recompile = headers
        .get(axum::http::header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .map_or(false, |cookie_str| {
            cookie_str.split(';').any(|p| {
                let trimmed = p.trim();
                trimmed == "aether_force_recompile=true"
                    || trimmed == "aether_force_recompile=1"
                    || trimmed == "aether_force_recompile=on"
            })
        });

    let is_force_recompile = match query.force_recompile.as_deref() {
        Some("true") | Some("1") | Some("on") => true,
        Some("false") | Some("0") | Some("off") => false,
        Some(_) => false,
        None => {
            if cookie_force_recompile {
                true
            } else if let Some(h) =
                headers.get("X-Aether-Force-Recompile").and_then(|v| v.to_str().ok())
            {
                matches!(h.trim().to_lowercase().as_str(), "true" | "1" | "on")
            } else {
                false
            }
        }
    };
    let is_only_if_cached = cache_control_hdr.contains("only-if-cached");
    let is_static_mode = is_only_if_cached || query.serving_mode.as_deref() == Some("static");

    let client_styles_hash = if is_studio_route { None } else { cookie_css_hash.as_deref() };
    let client_js_hash = if is_studio_route { None } else { cookie_js_hash.as_deref() };

    if is_static_mode && auth_seed_opt.is_none() && state.layout_provider.is_none() {
        let dist_root = state.project_root.join(&state.config.routing.dist_dir);
        let ext = if wants_pb { "pb" } else { "html" };
        if let Some(rel_buf) = sanitize_relative_path(&format!("{}.{}", route_clean, ext)) {
            if let Some(static_file_path) = resolve_confined_file(&dist_root, &rel_buf) {
                if let Ok(bytes) = std::fs::read(&static_file_path) {
                    let mime =
                        if wants_pb { "application/octet-stream" } else { "text/html; charset=utf-8" };
                    let mut resp_headers = HeaderMap::with_capacity(8);
                    resp_headers.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
                    let total_us = t_req_start.elapsed().as_micros() as u64;
                    let timing_str = format_server_timing(0, total_us, 0, 0, Some("Static CDN File"));
                    if let Ok(val) = HeaderValue::from_str(&timing_str) {
                        resp_headers.insert(HEADER_NAME_SERVER_TIMING.clone(), val);
                    }
                    resp_headers.insert(
                        HEADER_NAME_CACHE_STATUS.clone(),
                        HeaderValue::from_static(format_cache_status_str(0, Some("Static CDN File"))),
                    );
                    resp_headers.insert(CONTENT_LENGTH, HeaderValue::from(bytes.len()));
                    insert_trust_header(&mut resp_headers, app_cfg.is_route_trusted(route_clean));
                    if !url_prefixed {
                        insert_locale_vary_header(&mut resp_headers, &app_cfg);
                    }
                    resp_headers.insert(
                        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
                        ACCESS_CONTROL_EXPOSE_HDR.clone(),
                    );
                    return (axum::http::StatusCode::OK, resp_headers, bytes).into_response();
                }
            }
        }
    }

    let (mut live_user_data_val, default_json_str) =
        crate::dynamic_state::load_mock_data_for_route_entry(&state, route_clean);
    if let Some(ref seed) = auth_seed_opt {
        if let Some(authenticator) = crate::auth::resolve_authenticator(&state, &app_cfg) {
            if let Some(serde_json::Value::Object(extra_map)) =
                authenticator.route_data(route_clean, seed.principal.as_ref())
            {
                if !live_user_data_val.is_object() {
                    live_user_data_val = serde_json::json!({});
                }
                if let Some(obj) = live_user_data_val.as_object_mut() {
                    for (k, v) in extra_map {
                        obj.insert(k, v);
                    }
                }
            }
        }
        crate::auth::inject_auth_into_state_json(&mut live_user_data_val, seed);
    }
    let in_screen_cache = crate::jit::SCREEN_CACHE
        .read()
        .ok()
        .and_then(|guard| {
            guard.as_ref().map(|map| {
                map.contains_key(route_clean) || map.contains_key(&format!("/{}", route_clean))
            })
        })
        .unwrap_or(false);
    let has_custom_env = !in_screen_cache
        && !is_force_recompile
        && (theme_hint.as_deref().map_or(false, |t| t != "system" && t != "light")
            || query.scale.is_some()
            || platform_hint.is_some()
            || os_hint.is_some()
            || app_locale != app_cfg.i18n.default_locale);

    let live_user_data_json_str = if has_custom_env || auth_seed_opt.is_some() {
        if has_custom_env {
            inject_system_env_into_json(
                &mut live_user_data_val,
                theme_hint.as_deref(),
                query.scale.as_deref(),
                query.platform.as_deref(),
                os_hint,
                Some(&app_locale),
                Some(app_dir.as_str()),
            );
        }
        serde_json::to_string(&live_user_data_val).unwrap_or(default_json_str)
    } else {
        default_json_str
    };
    let live_user_data_json = &live_user_data_json_str;
    let t1_us = t_req_start.elapsed().as_micros();

    let unlocalized_client_lfh =
        unlocalize_client_lfh(client_cached_lfh, &app_locale, &app_cfg.i18n);
    // For mobile native protobuf requests, unlinked native views are pruned
    // (and affected root/subtree LFHs are salted) before LFH deduplication so a
    // client upgrade from an unlinked version to a linked version never matches
    // a pruned cached root or subtree LFH.
    // For web HTML requests (`!wants_pb`), never strip `visual_tree` when a full
    // HTML transcode is required (`is_no_cache`, `force_recompile`, or when
    // `SCREEN_CACHE` does not hold precomputed artifacts for this route).
    let preliminary_route_trusted = app_cfg.is_route_trusted(route_clean);
    let can_strip_visual_tree =
        (wants_pb && preliminary_route_trusted && state.layout_provider.is_none())
            || (!wants_pb
                && preliminary_route_trusted
                && !is_no_cache
                && !is_force_recompile
                && in_screen_cache
                && auth_seed_opt.is_none()
                && state.layout_provider.is_none());
    let resolve_client_lfh = if native_view_platform.is_some() || !can_strip_visual_tree {
        None
    } else {
        unlocalized_client_lfh.as_deref()
    };
    let resolve_client_bundle_id =
        if can_strip_visual_tree { client_bundle_id.as_deref() } else { None };
    let req_parts = state
        .layout_provider
        .is_some()
        .then(|| crate::RequestParts::from_headers_and_query(route_clean, &headers, None));
    let t_resolve_start = std::time::Instant::now();
    match crate::jit::resolve_layout_three_tier_with_request(
        &state,
        route_clean,
        resolve_client_lfh,
        live_user_data_json,
        &active_studies,
        resolve_client_bundle_id,
        None,
        is_force_recompile,
        Some(resolved_profile),
        req_parts.as_ref(),
    ) {
        Ok((
            mut layout_resp,
            source_type,
            tier,
            sub_tier,
            compile_us,
            transcode_us,
            io_us,
            stripped_html_bytes_delta,
        )) => {
            let total_resolve_us = t_resolve_start.elapsed().as_micros() as u64;
            let pure_resolve_us =
                total_resolve_us.saturating_sub(compile_us + transcode_us + io_us).max(1);
            // A 304 carries no body, so a native client whose styles or tokens
            // are stale gets the full response, which delivers them.
            let native_assets_stale = native_assets_req
                .as_ref()
                .is_some_and(|r| crate::handlers::native_assets::client_assets_stale(&state, r));

            // One trust & provenance decision per request (§4.2–4.3): runtime-supplied
            // layouts carrying executable scripts never run trusted in production, and
            // untrusted routes strip ungranted native-view capabilities before LFH dedup.
            let provenance = match sub_tier.as_deref() {
                Some("LayoutProvider") => crate::script_provenance::ScriptProvenance::Runtime,
                _ => crate::script_provenance::ScriptProvenance::CheckedInSource,
            };
            let route_trusted_by_cfg = matches!(source_type, LayoutSourceType::Markdown)
                || app_cfg.is_route_trusted(route_clean);
            let is_route_trusted = crate::script_provenance::effective_trust_for_layout(
                &state.mode,
                route_trusted_by_cfg,
                provenance,
                None,
                layout_resp.visual_tree(),
                &app_cfg,
            );
            let cap_pruned = if !is_route_trusted {
                crate::jit::web::prune_untrusted_native_view_capabilities_on_response(
                    &mut layout_resp,
                    route_clean,
                    &app_cfg,
                )
            } else {
                Vec::new()
            };
            let had_cap_pruning = !cap_pruned.is_empty();

            if let Some(ref platform) = native_view_platform {
                let pruned = crate::jit::web::prune_unlinked_native_views_on_response(
                    &mut layout_resp,
                    platform,
                    native_client_version.as_deref(),
                );
                if !pruned.is_empty() {
                    aether_log!(
                        "📦 [Native Views] {} {:?}: pruned unlinked {:?}",
                        platform,
                        native_client_version,
                        pruned
                    );
                }
                let dedup_lfh = if !is_force_recompile && !is_no_cache && !native_assets_stale {
                    unlocalized_client_lfh.as_deref()
                } else {
                    None
                };
                crate::jit::apply_lfh_deduplication_and_indexing(
                    &mut layout_resp,
                    route_clean,
                    dedup_lfh,
                    &state,
                );
            } else if wants_pb && (!preliminary_route_trusted || state.layout_provider.is_some()) {
                let dedup_lfh = if !is_force_recompile && !is_no_cache && !native_assets_stale {
                    unlocalized_client_lfh.as_deref()
                } else {
                    None
                };
                crate::jit::apply_lfh_deduplication_and_indexing(
                    &mut layout_resp,
                    route_clean,
                    dedup_lfh,
                    &state,
                );
            }

            let docs_src_root = state.project_root.join(&state.config.routing.src_dir);
            let mut localized_lfh =
                localize_lfh(&layout_resp.lfh().to_string(), &app_locale, &app_cfg.i18n);
            if let Some(doc_fp) = crate::docs_i18n::translated_doc_fingerprint(
                &app_cfg,
                &state.project_root,
                &docs_src_root,
                route_clean,
                &app_locale,
            ) {
                localized_lfh.push_str(&format!("_d{}", aether_common::base62::encode(doc_fp)));
            }
            // The locales this Markdown page is translated into, so `hreflang`
            // never advertises an untranslated fallback (`None` elsewhere).
            // Part of the ETag: adding a translation changes every locale's
            // alternates, including the default locale's.
            let page_locales = crate::docs_i18n::markdown_page_locales(
                &app_cfg,
                &state.project_root,
                &docs_src_root,
                route_clean,
            );
            if let Some(ref locales) = page_locales {
                let fp = aether_common::hash62_64(locales.join(",").as_bytes());
                localized_lfh.push_str(&format!("_l{fp}"));
            }
            layout_resp.set_lfh(localized_lfh);
            let etag_raw_str = layout_resp.lfh().to_string();
            let etag_quoted = layout_etag(&etag_raw_str, &etag_salt);

            let is_if_none_match = if_none_match_hits(&headers, &etag_quoted);

            let is_root_match = layout_resp.visual_tree().is_empty()
                || client_cached_lfh
                    .map(|h| {
                        !etag_raw_str.is_empty()
                            && (crate::jit::lfh_matches(&etag_raw_str, h)
                                || h.split(',').any(|part| {
                                    crate::jit::lfh_matches(&etag_raw_str, part.trim())
                                }))
                    })
                    .unwrap_or(false)
                || is_if_none_match;

            // A 304 says "keep what you hold": right only when this request carries no dynamic
            // state (route mock data in development, experiment flags). With dynamic state the
            // response is a 200 that carries it: a protobuf client that holds the layout gets
            // the state alone (`visual_tree` omitted), and a page is rendered with it.
            let has_non_sys_live_data = live_user_data_val
                .as_object()
                .is_some_and(|m| m.keys().any(|k| k != "sys" && !k.starts_with("sys.auth.")));
            let carries_dynamic_state = !active_studies.is_empty() || has_non_sys_live_data;
            let can_return_304 = if auth_seed_opt.is_some() {
                is_if_none_match && auth_status_override.is_none()
            } else {
                is_if_none_match || is_root_match
            };
            if can_return_304
                && !carries_dynamic_state
                && !is_force_recompile
                && !is_no_cache
                && !native_assets_stale
            {
                let mut resp_headers = axum::http::HeaderMap::new();
                let timing_str = format_server_timing(
                    0,
                    pure_resolve_us,
                    compile_us,
                    io_us,
                    Some(get_cache_tier_name(tier, sub_tier.as_deref())),
                );
                let cache_status_str = format_cache_status(tier, sub_tier.as_deref());
                if let Ok(val) = axum::http::HeaderValue::from_str(&timing_str) {
                    resp_headers.insert("Server-Timing", val);
                }
                if let Ok(val) = axum::http::HeaderValue::from_str(&cache_status_str) {
                    resp_headers.insert("Cache-Status", val);
                }
                if let Ok(val) = axum::http::HeaderValue::from_str(&format!(
                    "/{}",
                    route_clean.trim_start_matches('/')
                )) {
                    resp_headers.insert("X-Aether-Route", val);
                }
                insert_trust_header(&mut resp_headers, is_route_trusted);
                if !url_prefixed {
                    insert_locale_vary_header(&mut resp_headers, &app_cfg);
                }
                insert_lfh_vary_header(&mut resp_headers);
                if auth_seed_opt.is_some() {
                    crate::auth::insert_auth_vary_headers(&mut resp_headers);
                }
                resp_headers.insert(
                    axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
                    ACCESS_CONTROL_EXPOSE_HDR.clone(),
                );
                resp_headers.insert(
                    axum::http::header::ETAG,
                    axum::http::HeaderValue::from_str(&etag_quoted).unwrap(),
                );
                resp_headers.insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-cache"),
                );
                if let Some(ref seed) = auth_seed_opt {
                    crate::auth::apply_auth_cache_control(&mut resp_headers, seed, false);
                }
                return (axum::http::StatusCode::NOT_MODIFIED, resp_headers).into_response();
            }
            let mut cached_artifacts_opt = None;
            let mut cached_visual_tree: Option<Vec<u8>> = None;
            if !sub_tier.as_deref().is_some_and(|s| s.starts_with("LayoutProvider"))
                && !had_cap_pruning
                && (is_route_trusted || app_cfg.native_views.is_none())
            {
                if let Ok(guard) = crate::jit::SCREEN_CACHE.read() {
                    if let Some(ref map) = *guard {
                        if let Some(cached_entry) =
                            map.get(route_clean).or_else(|| map.get(&format!("/{}", route_clean)))
                        {
                            if let Some(ref artifacts) = cached_entry.precomputed_artifacts {
                                cached_artifacts_opt = Some(artifacts.clone());
                            }
                            if layout_resp.visual_tree().is_empty()
                                && !cached_entry.layout_response.visual_tree().is_empty()
                            {
                                cached_visual_tree =
                                    Some(cached_entry.layout_response.visual_tree().to_vec());
                            }
                        }
                    }
                }
            }

            let catalog_bundle = crate::config::get_cached_catalog_bundle();
            let mut messages_changed = false;
            // Markdown pages in a non-default locale: swap in the translated
            // document (or the original with an "untranslated" notice) and the
            // localized docs chrome before message localization runs.
            if let Some(doc_vt) = crate::docs_i18n::localized_markdown_screen_bytes(
                &app_cfg,
                &state.project_root,
                &docs_src_root,
                route_clean,
                &app_locale,
                &catalog_bundle,
            ) {
                layout_resp.set_visual_tree(&doc_vt);
                cached_visual_tree = None;
                cached_artifacts_opt = None;
                messages_changed = true;
            }
            let needs_vt_localization =
                app_locale != app_cfg.i18n.default_locale || cached_artifacts_opt.is_none();
            if needs_vt_localization {
                let cvt_matches_resp = !layout_resp.visual_tree().is_empty()
                    && cached_visual_tree.as_deref() == Some(layout_resp.visual_tree());
                if !layout_resp.visual_tree().is_empty() {
                    let (localized_vt, msg_diff) = localize_visual_tree_bytes(
                        layout_resp.visual_tree(),
                        &app_locale,
                        &app_cfg.i18n,
                        &catalog_bundle,
                    );
                    if let Some(vt) = localized_vt {
                        if cvt_matches_resp {
                            cached_visual_tree = Some(vt.clone());
                        }
                        layout_resp.set_visual_tree(vt);
                    }
                    messages_changed |= msg_diff;
                }
                if !cvt_matches_resp {
                    if let Some(ref mut cvt) = cached_visual_tree {
                        let (localized_vt, msg_diff) = localize_visual_tree_bytes(
                            cvt,
                            &app_locale,
                            &app_cfg.i18n,
                            &catalog_bundle,
                        );
                        if let Some(vt) = localized_vt {
                            *cvt = vt;
                        }
                        messages_changed |= msg_diff;
                    }
                }
            }

            let screen_pins = if let Some(ref art) = cached_artifacts_opt {
                ScreenPins {
                    lang: art
                        .language_tag
                        .as_deref()
                        .and_then(aether_common::locale_direction::canonicalize_tag),
                    dir: match art.layout_direction.as_deref() {
                        Some("ltr") => Some(Direction::Ltr),
                        Some("rtl") => Some(Direction::Rtl),
                        _ => None,
                    },
                }
            } else {
                let visual_tree_for_meta: &[u8] = if !layout_resp.visual_tree().is_empty() {
                    layout_resp.visual_tree()
                } else {
                    cached_visual_tree.as_deref().unwrap_or(&[])
                };
                ScreenPins::from_visual_tree(visual_tree_for_meta)
            };
            let root_dir = stamp_locale_and_direction(
                &mut layout_resp,
                &app_cfg.i18n,
                &app_locale,
                &screen_pins,
            );

            let is_live_sys_only = auth_seed_opt.is_none()
                && live_user_data_val
                    .as_object()
                    .map_or(true, |m| m.is_empty() || (m.len() == 1 && m.contains_key("sys")));
            let can_use_sys_only_state = !wants_pb
                && !is_crawler_or_no_js
                && app_locale == app_cfg.i18n.default_locale
                && !messages_changed
                && is_live_sys_only
                && active_studies.is_empty()
                && reusable_artifacts(
                    cached_artifacts_opt.clone(),
                    is_route_trusted,
                    true,
                    &screen_pins,
                )
                .map_or(false, |art| !art.has_sys_repeater_slot());

            let (dynamic_state_val, page_theme): (serde_json::Value, Option<String>) =
                if can_use_sys_only_state {
                    let pt: Option<String> = cached_artifacts_opt
                        .as_ref()
                        .and_then(|art| {
                            art.dynamic_state.get("sys.theme").and_then(|v| v.as_str()).or_else(
                                || {
                                    art.dynamic_state
                                        .get("sys")
                                        .and_then(|s| s.get("theme"))
                                        .and_then(|v| v.as_str())
                                },
                            )
                        })
                        .map(|s| s.to_string());
                    let eff_t = query_theme
                        .as_deref()
                        .or_else(|| pt.as_deref())
                        .or_else(|| cookie_theme.as_deref())
                        .or_else(|| header_theme.as_deref())
                        .or_else(|| query.theme.as_deref());
                    let mut sys_val = if live_user_data_val.is_object() {
                        live_user_data_val
                    } else {
                        serde_json::json!({})
                    };
                    inject_system_env_into_json(
                        &mut sys_val,
                        eff_t,
                        query.scale.as_deref(),
                        query.platform.as_deref(),
                        os_hint,
                        Some(&app_locale),
                        Some(root_dir.as_str()),
                    );
                    (sys_val, pt)
                } else {
                    let mut full_val: serde_json::Value = cached_artifacts_opt
                        .as_ref()
                        .and_then(|art| {
                            if art.dynamic_state.is_object()
                                && !art.dynamic_state.as_object().map_or(true, |m| m.is_empty())
                            {
                                Some(art.dynamic_state.clone())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| {
                            serde_json::from_str(
                                std::str::from_utf8(layout_resp.dynamic_state()).unwrap_or("{}"),
                            )
                            .unwrap_or_else(|_| serde_json::json!({}))
                        });
                    if full_val.is_null() || !full_val.is_object() {
                        full_val = serde_json::json!({});
                    }
                    if let (Some(base_obj), Some(live_obj)) =
                        (full_val.as_object_mut(), live_user_data_val.as_object())
                    {
                        for (k, v) in live_obj {
                            if k == "sys" {
                                if let (Some(base_sys), Some(live_sys)) = (
                                    base_obj.get_mut("sys").and_then(|s| s.as_object_mut()),
                                    v.as_object(),
                                ) {
                                    for (sk, sv) in live_sys {
                                        base_sys.insert(sk.clone(), sv.clone());
                                    }
                                    continue;
                                }
                            }
                            base_obj.insert(k.clone(), v.clone());
                        }
                    }
                    if !active_studies.is_empty() {
                        if let Some(base_obj) = full_val.as_object_mut() {
                            crate::dynamic_state::apply_experiments_to_state(
                                base_obj,
                                &active_studies,
                            );
                        }
                    }
                    if let Some(base_obj) = full_val.as_object_mut() {
                        base_obj.remove("diagnostics");
                    }
                    let pt: Option<String> = full_val
                        .get("sys.theme")
                        .and_then(|v| v.as_str())
                        .or_else(|| {
                            full_val
                                .get("sys")
                                .and_then(|s| s.get("theme"))
                                .and_then(|v| v.as_str())
                        })
                        .or_else(|| {
                            cached_artifacts_opt.as_ref().and_then(|art| {
                                art.dynamic_state.get("sys.theme").and_then(|v| v.as_str()).or_else(
                                    || {
                                        art.dynamic_state
                                            .get("sys")
                                            .and_then(|s| s.get("theme"))
                                            .and_then(|v| v.as_str())
                                    },
                                )
                            })
                        })
                        .map(|s| s.to_string());
                    let eff_t = query_theme
                        .as_deref()
                        .or_else(|| pt.as_deref())
                        .or_else(|| cookie_theme.as_deref())
                        .or_else(|| header_theme.as_deref())
                        .or_else(|| query.theme.as_deref());
                    inject_system_env_into_json(
                        &mut full_val,
                        eff_t,
                        query.scale.as_deref(),
                        query.platform.as_deref(),
                        os_hint,
                        Some(&app_locale),
                        Some(root_dir.as_str()),
                    );
                    (full_val, pt)
                };
            let effective_theme_hint = query_theme
                .as_deref()
                .or_else(|| page_theme.as_deref())
                .or_else(|| cookie_theme.as_deref())
                .or_else(|| header_theme.as_deref());

            let resp_css_hash = layout_resp.styles_hash().to_string();
            let (active_hash, active_url) = crate::jit::engine::resolve_styles_metadata();
            let css_hash_str = if !resp_css_hash.is_empty() {
                resp_css_hash
            } else if let (Some(ah), Some(_)) = (active_hash, active_url) {
                ah
            } else {
                String::new()
            };
            let is_client_css_cached =
                !css_hash_str.is_empty() && client_styles_hash == Some(&css_hash_str);
            let inline_strategy = app_cfg.framework_styles.inline;
            let loaded_css = match inline_strategy {
                aether_web_ssr::css::StyleInlineStrategy::Always => {
                    if !css_hash_str.is_empty() {
                        crate::jit::get_or_load_css_by_hash(&state, &css_hash_str)
                            .or_else(|| state.resolver.get_stylesheet_by_hash(&css_hash_str))
                    } else {
                        None
                    }
                }
                aether_web_ssr::css::StyleInlineStrategy::Never => None,
                aether_web_ssr::css::StyleInlineStrategy::Cold => {
                    if !is_client_css_cached && !css_hash_str.is_empty() {
                        crate::jit::get_or_load_css_by_hash(&state, &css_hash_str)
                            .or_else(|| state.resolver.get_stylesheet_by_hash(&css_hash_str))
                    } else {
                        None
                    }
                }
            };
            let css_content_str = loaded_css.as_deref().unwrap_or("");

            let client_version = headers
                .get("x-aether-client-version")
                .and_then(|h| h.to_str().ok())
                .or(query.client_version.as_deref());

            if wants_pb {
                if let Some(ref native_req) = native_assets_req {
                    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
                    crate::handlers::native_assets::finalize_native_response(
                        &mut layout_resp,
                        native_req,
                        &dist_root,
                    );
                }

                let render_state_str =
                    serde_json::to_string(&dynamic_state_val).unwrap_or_default();
                attach_native_state_delta_with_screen(
                    &mut layout_resp,
                    render_state_str.as_bytes(),
                    cached_visual_tree.as_deref(),
                );
                layout_resp.set_is_trusted(is_route_trusted);

                // A client that accepts a streamed layout gets the shell first and each
                // held-back `SUSPENSE`'s content after it, in one chunked response
                // (STATE_SEMANTICS.md §27 rule 6), as the web gets its page.
                let stream_frames = if layout_stream::wants_layout_stream(&headers) {
                    layout_stream::layout_stream_frames(&layout_resp)
                } else {
                    None
                };

                let ssr_start = std::time::Instant::now();
                let body_bytes = match stream_frames {
                    Some(_) => Ok(Vec::new()),
                    None => layout_resp.serialize().map(|b| b.to_vec()),
                };
                if let Ok(bytes) = body_bytes {
                    let ssr_us = ssr_start.elapsed().as_micros() as u64;
                    let timing_str = format_server_timing(
                        ssr_us,
                        pure_resolve_us,
                        compile_us,
                        io_us,
                        Some(get_cache_tier_name(tier, sub_tier.as_deref())),
                    );
                    let mut resp_headers = HeaderMap::with_capacity(8);
                    resp_headers.insert(
                        CONTENT_TYPE,
                        HeaderValue::from_static(if stream_frames.is_some() {
                            layout_stream::LAYOUT_STREAM_CONTENT_TYPE
                        } else {
                            "application/octet-stream"
                        }),
                    );
                    if let Ok(val) = HeaderValue::from_str(&timing_str) {
                        resp_headers.insert(HEADER_NAME_SERVER_TIMING.clone(), val);
                    }
                    resp_headers.insert(
                        HEADER_NAME_CACHE_STATUS.clone(),
                        HeaderValue::from_static(format_cache_status_str(
                            tier,
                            sub_tier.as_deref(),
                        )),
                    );
                    // A streamed response's frame 0 is a shell, never the route's layout: it
                    // carries no ETag, so it is never revalidated as one.
                    if stream_frames.is_none() {
                        if let Ok(val) = HeaderValue::from_str(&etag_quoted) {
                            resp_headers.insert(ETAG, val);
                        }
                        resp_headers.insert(CONTENT_LENGTH, HeaderValue::from(bytes.len()));
                    }
                    resp_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                    insert_trust_header(&mut resp_headers, is_route_trusted);
                    if !url_prefixed {
                        insert_locale_vary_header(&mut resp_headers, &app_cfg);
                    }
                    insert_lfh_vary_header(&mut resp_headers);
                    // Streamed or whole, by `Accept`.
                    resp_headers.append(VARY, HeaderValue::from_static("Accept"));
                    if let Some(ref seed) = auth_seed_opt {
                        crate::auth::insert_auth_vary_headers(&mut resp_headers);
                        crate::auth::apply_auth_cache_control(
                            &mut resp_headers,
                            seed,
                            auth_status_override.is_some(),
                        );
                    }
                    resp_headers.insert(
                        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
                        ACCESS_CONTROL_EXPOSE_HDR.clone(),
                    );
                    let status = auth_status_override.unwrap_or(axum::http::StatusCode::OK);
                    if let Some(frames) = stream_frames {
                        // One body chunk per frame, so each reaches the client as it is
                        // written (`Transfer-Encoding: chunked`).
                        let chunks = layout_stream::framed_chunks(frames)
                            .into_iter()
                            .map(|c| Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(c)));
                        let body = axum::body::Body::from_stream(tokio_stream::iter(chunks));
                        return (status, resp_headers, body).into_response();
                    }
                    return (status, resp_headers, bytes).into_response();
                }
            }

            // Everything but protobuf is the route's HTML page.
            {
                let css_to_embed = match inline_strategy {
                    aether_web_ssr::css::StyleInlineStrategy::Always => css_content_str,
                    aether_web_ssr::css::StyleInlineStrategy::Never => "",
                    aether_web_ssr::css::StyleInlineStrategy::Cold => {
                        if is_client_css_cached {
                            aether_log!("   ⚡ [Http Gateway] Client styles hash matches ({}). Suppressing embedded CSS in SSR page!", css_hash_str);
                            ""
                        } else {
                            css_content_str
                        }
                    }
                };

                let live_runtime_hash = crate::jit::web::get_live_aetherux_runtime_hash(
                    &state.project_root,
                    &state.config.routing.dist_dir,
                    &state.runtime_cache,
                );

                let effective_client_js_hash = {
                    if client_js_hash == Some(live_runtime_hash.as_str()) {
                        aether_log!("   ⚡ [Http Gateway] Universal Cookie JS hash matches ({}). Suppressing embedded JS in SSR page!", live_runtime_hash);
                    }
                    client_js_hash
                };

                let needs_inline_runtime_js = !wants_spa_format
                    && match app_cfg.framework_scripts.inline {
                        aether_web_ssr::css::ScriptInlineStrategy::Always => true,
                        aether_web_ssr::css::ScriptInlineStrategy::Never => false,
                        aether_web_ssr::css::ScriptInlineStrategy::Cold => {
                            effective_client_js_hash != Some("warm")
                                && effective_client_js_hash != Some(live_runtime_hash.as_str())
                        }
                    };
                let live_runtime_js_opt = if needs_inline_runtime_js {
                    Some(
                        crate::jit::web::get_live_aetherux_runtime(
                            &state.project_root,
                            &state.config.routing.dist_dir,
                            &state.runtime_cache,
                        )
                        .0,
                    )
                } else {
                    None
                };

                // Cached artifacts are rendered with windowed repeaters, so a
                // crawler or no-JS request always renders afresh. They are also
                // rendered from the layout's initial state alone, so a request
                // that carries dynamic state (route mock data in development,
                // experiment flags) renders afresh with it.
                let artifacts = match reusable_artifacts(
                    cached_artifacts_opt
                        .filter(|_| !is_crawler_or_no_js && is_live_sys_only)
                        .filter(|_| active_studies.is_empty()),
                    is_route_trusted,
                    app_locale == app_cfg.i18n.default_locale && !messages_changed,
                    &screen_pins,
                ) {
                    Some(art) => art,
                    None => {
                        let global_style_url = if css_hash_str.is_empty() {
                            "".to_string()
                        } else {
                            format!("/_aether/styles/aether.{}.css", css_hash_str)
                        };
                        let vt_bytes: &[u8] = if !layout_resp.visual_tree().is_empty() {
                            layout_resp.visual_tree()
                        } else {
                            cached_visual_tree.as_deref().unwrap_or(&[])
                        };
                        let render_options = aether_web_ssr::SsrRenderOptions {
                            is_crawler_or_no_js,
                            ..Default::default()
                        };
                        let mut art = match aether_web_ssr::transcode_protobuf_direct_single_pass_with_parsed_state(
                            vt_bytes,
                            route_clean,
                            &global_style_url,
                            &css_hash_str,
                            Some(&dynamic_state_val),
                            state.mode == "development",
                            &state.atomic_registry.read().unwrap(),
                            is_route_trusted,
                            &render_options,
                        ) {
                            Ok(art) => art,
                            Err(e) => {
                                return (
                                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                                    format!("Failed to transcode visual tree protobuf: {}", e),
                                )
                                    .into_response();
                            }
                        };
                        if !art.lfh.is_empty() {
                            art.lfh = localize_lfh(&art.lfh, &app_locale, &app_cfg.i18n);
                        }
                        apply_route_trust(&mut art, is_route_trusted);
                        crate::route_scripts::register(&art.route, &art.route_scripts);
                        std::sync::Arc::new(art)
                    }
                };

                let ssr_start = std::time::Instant::now();
                let (chunk1, chunk2_engine, deferred_html_chunks, chunk2_tail) =
                    crate::jit::web::build_web_html_chunks_for_page_with_parsed_state(
                        &artifacts,
                        if wants_spa_format { "" } else { css_to_embed },
                        &css_hash_str,
                        Some(&dynamic_state_val),
                        effective_client_js_hash,
                        true, // is_standalone_page = true
                        effective_theme_hint,
                        query.platform.as_deref(),
                        query.scale.as_deref(),
                        live_runtime_js_opt.as_deref(),
                        Some(&live_runtime_hash),
                        state.mode == "development",
                        advertise_dict,
                        !wants_spa_format,
                        is_studio_route,
                        page_locales,
                    );
                let chunk1 = if is_studio_route {
                    chunk1.replace(
                        r#"<link rel="icon" href="/favicon.svg" type="image/svg+xml">"#,
                        r#"<link rel="icon" type="image/x-icon" href="/_aether/studio/images/favicon.ico">"#,
                    )
                } else {
                    chunk1
                };
                let ssr_us = transcode_us + ssr_start.elapsed().as_micros() as u64;

                static DEV_PILL: &str = r#"<ae-dev-pill id="__ae_dev_pill__" style="position:fixed;bottom:16px;right:16px;z-index:999999"></ae-dev-pill><script type="module" src="/_aether/scripts/dev_pill.js" async></script>"#;

                let dev_pill =
                    if state.mode == "development" && !is_studio_route && !wants_spa_format {
                        DEV_PILL
                    } else {
                        ""
                    };
                let total_len = chunk1.len()
                    + chunk2_engine.len()
                    + deferred_html_chunks.iter().map(|d| d.len()).sum::<usize>()
                    + dev_pill.len()
                    + chunk2_tail.len();
                let mut body_bytes = Vec::with_capacity(total_len);
                body_bytes.extend_from_slice(chunk1.as_bytes());
                body_bytes.extend_from_slice(chunk2_engine.as_bytes());
                for d in &deferred_html_chunks {
                    body_bytes.extend_from_slice(d.as_bytes());
                }
                if !dev_pill.is_empty() {
                    body_bytes.extend_from_slice(dev_pill.as_bytes());
                }
                body_bytes.extend_from_slice(chunk2_tail.as_bytes());

                let total_server_us = t_req_start.elapsed().as_micros() as u64;
                let timing_str = format_server_timing(
                    ssr_us,
                    pure_resolve_us,
                    compile_us,
                    io_us,
                    Some(get_cache_tier_name(tier, sub_tier.as_deref())),
                );

                let canonical_route_header = format!("/{}", route_clean.trim_start_matches('/'));
                let mut resp_headers = HeaderMap::with_capacity(16);
                resp_headers
                    .insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
                resp_headers.insert(
                    HeaderName::from_static("accept-ch"),
                    HeaderValue::from_static("Sec-CH-UA-Platform"),
                );
                resp_headers
                    .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache, must-revalidate"));
                resp_headers.insert(PRAGMA, HeaderValue::from_static("no-cache"));
                resp_headers.insert(EXPIRES, HeaderValue::from_static("0"));
                if !is_studio_route {
                    let max_age = 31536000;
                    let cookie_val = format!(
                        "ae_cache=js:{}|css:{}; Path=/; SameSite=Lax; Max-Age={}",
                        live_runtime_hash, css_hash_str, max_age
                    );
                    if let Ok(val) = HeaderValue::from_str(&cookie_val) {
                        resp_headers.insert(SET_COOKIE, val);
                    }
                }
                if let Ok(val) = HeaderValue::from_str(&timing_str) {
                    resp_headers.insert(HEADER_NAME_SERVER_TIMING.clone(), val);
                }
                resp_headers.insert(
                    HEADER_NAME_CACHE_STATUS.clone(),
                    HeaderValue::from_static(format_cache_status_str(tier, sub_tier.as_deref())),
                );
                if let Ok(val) = HeaderValue::from_str(&etag_quoted) {
                    resp_headers.insert(ETAG, val);
                }
                resp_headers.insert(CONTENT_LENGTH, HeaderValue::from(body_bytes.len()));
                if let Ok(val) = HeaderValue::from_str(&canonical_route_header) {
                    resp_headers.insert(HEADER_NAME_X_AETHER_ROUTE.clone(), val);
                }
                insert_trust_header(&mut resp_headers, is_route_trusted);
                if !url_prefixed {
                    insert_locale_vary_header(&mut resp_headers, &app_cfg);
                }
                insert_lfh_vary_header(&mut resp_headers);
                if let Some(ref seed) = auth_seed_opt {
                    crate::auth::insert_auth_vary_headers(&mut resp_headers);
                    crate::auth::apply_auth_cache_control(
                        &mut resp_headers,
                        seed,
                        auth_status_override.is_some(),
                    );
                }
                insert_route_script_link(&mut resp_headers, &headers, &artifacts);
                resp_headers.insert(
                    axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
                    ACCESS_CONTROL_EXPOSE_HDR.clone(),
                );

                return (
                    auth_status_override.unwrap_or(axum::http::StatusCode::OK),
                    resp_headers,
                    axum::body::Bytes::from(body_bytes),
                )
                    .into_response();
            }
        }
        Err(e) => layout_error_response(
            e,
            &state,
            route_clean,
            &headers,
            &query,
            profile_str,
            wants_pb,
            native_assets_req.as_ref(),
            advertise_dict,
            [query_theme.as_deref(), cookie_theme.as_deref(), header_theme.as_deref()],
        ),
    }
}

#[path = "layout_dev.rs"]
mod layout_dev;
#[path = "layout_error.rs"]
mod layout_error;
#[path = "layout_request.rs"]
mod layout_request;
#[path = "layout_stream.rs"]
pub mod layout_stream;
#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;

pub use layout_dev::*;
use layout_error::*;
pub use layout_request::*;
