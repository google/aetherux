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

fn artifacts() -> aether_web_ssr::CanonicalLayoutArtifacts {
    aether_web_ssr::CanonicalLayoutArtifacts {
        route: "/docs/intro".to_string(),
        route_scripts: aether_web_ssr::RouteScripts {
            page_js: "export {};".to_string(),
            page_hash: "0123abcd".to_string(),
            sandbox_js: None,
            sandbox_hash: None,
        },
        ..Default::default()
    }
}

fn link_for(dest: Option<&str>) -> (Option<String>, Vec<String>) {
    let mut request = HeaderMap::new();
    if let Some(d) = dest {
        request.insert("sec-fetch-dest", HeaderValue::from_str(d).unwrap());
    }
    let mut headers = HeaderMap::new();
    insert_route_script_link(&mut headers, &request, &artifacts());
    let link = headers.get(axum::http::header::LINK).map(|v| v.to_str().unwrap().to_string());
    let vary = headers
        .get_all(axum::http::header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    (link, vary)
}

#[test]
fn route_script_link_on_fetches_only() {
    let expected = format!(
        "<{}docs/intro.0123abcd.js>; rel=modulepreload",
        aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX
    );
    for dest in [Some("empty"), None] {
        let (link, vary) = link_for(dest);
        assert_eq!(link.as_deref(), Some(expected.as_str()), "dest {dest:?}");
        assert_eq!(vary, vec!["Sec-Fetch-Dest".to_string()]);
    }
    for dest in ["document", "iframe", "frame"] {
        let (link, vary) = link_for(Some(dest));
        assert_eq!(link, None, "dest {dest}");
        assert_eq!(vary, vec!["Sec-Fetch-Dest".to_string()]);
    }
}

#[test]
fn no_route_script_no_link() {
    let mut headers = HeaderMap::new();
    let a =
        aether_web_ssr::CanonicalLayoutArtifacts { route: "/x".to_string(), ..Default::default() };
    insert_route_script_link(&mut headers, &HeaderMap::new(), &a);
    assert!(headers.get(axum::http::header::LINK).is_none());
}

#[test]
fn wants_protobuf_only_for_protobuf_signals() {
    let accept = |v: &str| {
        let mut h = HeaderMap::new();
        h.insert(ACCEPT, HeaderValue::from_str(v).unwrap());
        h
    };
    let none = HeaderMap::new();
    assert!(wants_protobuf(Some("pb"), "docs/intro", &none));
    assert!(wants_protobuf(None, "docs/intro.pb", &none));
    assert!(wants_protobuf(None, "docs/intro", &accept("application/x-protobuf")));
    assert!(wants_protobuf(None, "docs/intro", &accept("application/octet-stream")));
    // Everything else is the HTML page, including the retired JSON forms.
    assert!(!wants_protobuf(None, "docs/intro", &none));
    assert!(!wants_protobuf(Some("json"), "docs/intro", &none));
    assert!(!wants_protobuf(Some("fragment"), "docs/intro", &none));
    assert!(!wants_protobuf(None, "docs/intro", &accept("application/json")));
    assert!(!wants_protobuf(None, "docs/intro", &accept("text/html,*/*")));

    assert!(wants_markdown(Some("md"), &none));
    assert!(wants_markdown(Some("markdown"), &none));
    assert!(wants_markdown(None, &accept("text/markdown")));
    assert!(wants_markdown(None, &accept("text/markdown, text/html;q=0.9")));
    assert!(!wants_markdown(None, &none));
    assert!(!wants_markdown(None, &accept("text/html,application/xhtml+xml,*/*;q=0.8")));
}

#[test]
fn wants_spa_only_for_spa_signals() {
    let dest = |v: &str| {
        let mut h = HeaderMap::new();
        h.insert("sec-fetch-dest", HeaderValue::from_str(v).unwrap());
        h
    };
    let none = HeaderMap::new();
    assert!(wants_spa(Some("spa"), &none));
    assert!(wants_spa(None, &dest("empty")));
    assert!(!wants_spa(None, &none));
    assert!(!wants_spa(Some("page"), &none));
    assert!(!wants_spa(None, &dest("document")));
    assert!(!wants_spa(None, &dest("iframe")));
    assert!(!wants_spa(Some("page"), &dest("empty")));
}

fn test_server_state() -> ServerState {
    use std::sync::{Arc, RwLock};
    let project_root = std::env::temp_dir();
    ServerState {
        resolver: Arc::new(aether_host_resolver::HostResolver::new()),
        hot_reload_tx: None,
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: crate::config::ServerConfig::default(),
        atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        ))),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        runtime_cache: Arc::new(RwLock::new(Some(crate::state::RuntimeCacheEntry {
            content: "/* test runtime */".to_string(),
            hash: "abcdef12".to_string(),
        }))),
        mode: "development".to_string(),
        project_root: project_root.clone(),
        aether_root: project_root,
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
    }
}

fn cache_test_screen(
    route: &str,
    pinned_lang: Option<&str>,
    pinned_dir: Option<layout_rust_proto::LayoutDirection>,
    with_locale_slot: bool,
) {
    use std::sync::Arc;
    let mut screen = layout_rust_proto::UIScreen::new();
    if let Some(l) = pinned_lang {
        screen.set_language_tag(l);
    }
    if let Some(d) = pinned_dir {
        screen.set_layout_direction(d);
    }
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    if with_locale_slot {
        let mut txt = layout_rust_proto::UINode::new();
        txt.set_id("loc_txt");
        txt.set_type(layout_rust_proto::NodeType::Text);
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key("text");
        binding.ast_mut().ident_expr_mut().set_name("sys.locale");
        txt.state_bindings_mut().push(binding);

        let mut dir_txt = layout_rust_proto::UINode::new();
        dir_txt.set_id("dir_txt");
        dir_txt.set_type(layout_rust_proto::NodeType::Text);
        let mut dir_binding = layout_rust_proto::StateBinding::new();
        dir_binding.set_key("text");
        dir_binding.ast_mut().ident_expr_mut().set_name("sys.dir");
        dir_txt.state_bindings_mut().push(dir_binding);

        root.children_mut().push(txt);
        root.children_mut().push(dir_txt);
    }
    screen.set_root(root);

    let vt_bytes = screen.serialize().unwrap().to_vec();
    let mut resp = layout_rust_proto::LayoutResponse::new();
    resp.set_lfh(format!("lfh_{route}"));
    resp.set_visual_tree(vt_bytes.clone());
    resp.set_dynamic_state(b"{}".to_vec());

    // Precompute default artifacts ("en" / "ltr") to verify cache isolation when
    // another locale is negotiated.
    let reg =
        aether_web_ssr::FrozenAtomicRegistry::new(aether_web_ssr::CompilationMode::Development);
    let precomputed = aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
        &vt_bytes,
        route,
        "",
        "",
        r#"{"sys":{"locale":"en","dir":"ltr"}}"#,
        true,
        &reg,
        false,
    )
    .ok()
    .map(|mut art| {
        apply_route_trust(&mut art, false);
        Arc::new(art)
    });

    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: precomputed,
        diagnostics: Arc::default(),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(route.to_string(), entry.clone());
    map.insert(format!("/{route}"), entry);
}

async fn run_layout_req(
    route: &str,
    lang_query: Option<&str>,
    format: Option<&str>,
    headers: &[(&str, &str)],
) -> (axum::http::StatusCode, HeaderMap, Vec<u8>) {
    let mut hdrs = HeaderMap::new();
    for (k, v) in headers {
        hdrs.insert(
            HeaderName::from_bytes(k.as_bytes()).unwrap(),
            HeaderValue::from_str(v).unwrap(),
        );
    }
    let query = LayoutQuery {
        route: route.to_string(),
        lang: lang_query.map(str::to_string),
        format: format.map(str::to_string),
        ..Default::default()
    };
    let resp = handle_web_layout_request(hdrs, Query(query), State(test_server_state()))
        .await
        .into_response();
    let status = resp.status();
    let out_hdrs = resp.headers().clone();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec();
    (status, out_hdrs, body)
}

fn multi_locale_app_config() -> crate::config::AppConfig {
    serde_json::from_value(serde_json::json!({
        "i18n": {
            "default_locale": "en",
            "supported_locales": ["en", "fr", "ar", "zh-Hant"]
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn m1_2_negotiation_precedence_and_protobuf_fields() {
    use aether_web_ssr::ProtoParse as _;
    crate::config::set_test_app_config_override(Some(multi_locale_app_config()));
    let route = "zz_m1_2_precedence";
    cache_test_screen(route, None, None, false);

    // 1. Default locale when no signals are present
    let (status, _, body) = run_layout_req(route, None, Some("pb"), &[]).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "en");
    assert_eq!(resp.layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    // 2. Accept-Language selects "fr"
    let (_, _, body) =
        run_layout_req(route, None, Some("pb"), &[("accept-language", "de-DE, fr-CA;q=0.8")]).await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "fr");
    assert_eq!(resp.layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    // 3. Cookie `ae_locale` beats `Accept-Language` and sets RTL for "ar"
    let (_, _, body) = run_layout_req(
        route,
        None,
        Some("pb"),
        &[("cookie", "ae_locale=ar-EG"), ("accept-language", "fr")],
    )
    .await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "ar");
    assert_eq!(resp.layout_direction(), layout_rust_proto::LayoutDirection::Rtl);

    // 4. Query `?lang=` beats cookie and `Accept-Language`
    let (_, _, body) = run_layout_req(
        route,
        Some("zh-TW"),
        Some("pb"),
        &[("cookie", "ae_locale=ar"), ("accept-language", "fr")],
    )
    .await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "zh-Hant");
    assert_eq!(resp.layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    // 5. Unsupported `?lang=` falls through to cookie `ae_locale`
    let (_, _, body) = run_layout_req(
        route,
        Some("de"),
        Some("pb"),
        &[("cookie", "ae_locale=fr"), ("accept-language", "ar")],
    )
    .await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "fr");

    // 6. Aether Studio (`_aether/studio`), home (`index`), and English-only tutorial routes
    //    (`00_`..`16_`) stay in default locale (`en`, `Ltr`) even when `ae_locale=ar` cookie or
    //    `?lang=ar` is present. An app's own `studio` route is localized like any other.
    for unlocalized in ["_aether/studio", "index", "jsx/16_entities"] {
        cache_test_screen(unlocalized, None, None, false);
        let (_, _, body_unloc) = run_layout_req(
            unlocalized,
            Some("ar"),
            Some("pb"),
            &[("cookie", "ae_locale=ar"), ("accept-language", "ar")],
        )
        .await;
        let resp_unloc = layout_rust_proto::LayoutResponse::parse(&body_unloc).unwrap();
        assert_eq!(resp_unloc.locale().to_str().unwrap(), "en", "route {unlocalized}");
        assert_eq!(
            resp_unloc.layout_direction(),
            layout_rust_proto::LayoutDirection::Ltr,
            "route {unlocalized}"
        );
    }

    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn m1_2_pinned_screen_language_and_direction_override_dir_not_locale() {
    use aether_web_ssr::ProtoParse as _;
    crate::config::set_test_app_config_override(Some(multi_locale_app_config()));

    // Screen pinned to `lang="ar"` (natural RTL), while app locale negotiates to `"en"`.
    let route_ar = "zz_m1_2_pinned_ar";
    cache_test_screen(route_ar, Some("ar"), None, false);
    let (_, _, body) = run_layout_req(route_ar, Some("en"), Some("pb"), &[]).await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "en", "sys.locale stays on app locale");
    assert_eq!(
        resp.layout_direction(),
        layout_rust_proto::LayoutDirection::Rtl,
        "root direction follows pinned screen language"
    );

    // Screen pinned to explicit `layout_direction = Ltr` even when app locale is `"ar"`.
    let route_ltr = "zz_m1_2_pinned_ltr";
    cache_test_screen(route_ltr, None, Some(layout_rust_proto::LayoutDirection::Ltr), false);
    let (_, _, body) = run_layout_req(route_ltr, Some("ar"), Some("pb"), &[]).await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(resp.locale().to_str().unwrap(), "ar");
    assert_eq!(resp.layout_direction(), layout_rust_proto::LayoutDirection::Ltr);

    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn a_stream_request_for_a_layout_with_nothing_to_stream_gets_it_whole() {
    let route = "zz_w2_whole";
    cache_test_screen(route, None, None, false);
    let (status, hdrs, body) = run_layout_req(
        route,
        None,
        Some("pb"),
        &[("accept", "application/x-aether-layout-stream, application/octet-stream")],
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(hdrs.get(CONTENT_TYPE).unwrap(), "application/octet-stream");
    assert!(hdrs.get(ETAG).is_some());
    assert!(hdrs.get_all(axum::http::header::VARY).iter().any(|v| v == "Accept"));
    use aether_web_ssr::ProtoParse as _;
    assert!(!layout_rust_proto::LayoutResponse::parse(&body).unwrap().has_tree_patches());
}

#[tokio::test]
async fn m1_2_vary_header_gated_on_multiple_supported_locales() {
    let route = "zz_m1_2_vary";
    cache_test_screen(route, None, None, false);

    // Single-locale config: no `Vary: Accept-Language, Cookie`
    crate::config::set_test_app_config_override(Some(crate::config::AppConfig::default()));
    let (_, hdrs_html, _) = run_layout_req(route, None, None, &[]).await;
    let varies_single: Vec<String> = hdrs_html
        .get_all(axum::http::header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    assert!(
        !varies_single.iter().any(|v| v.contains("Accept-Language")),
        "single-locale app must not emit Vary: Accept-Language, Cookie: {varies_single:?}"
    );

    // Multi-locale config: emits `Vary: Accept-Language, Cookie` on HTML, PB, and 304
    crate::config::set_test_app_config_override(Some(multi_locale_app_config()));
    let (_, hdrs_multi_html, _) = run_layout_req(route, None, None, &[]).await;
    let varies_multi: Vec<String> = hdrs_multi_html
        .get_all(axum::http::header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    assert!(
        varies_multi.iter().any(|v| v == "Accept-Language, Cookie"),
        "multi-locale HTML response must include Vary: Accept-Language, Cookie: {varies_multi:?}"
    );

    let (_, hdrs_multi_pb, _) = run_layout_req(route, None, Some("pb"), &[]).await;
    assert_eq!(
        hdrs_multi_pb.get(axum::http::header::VARY).unwrap().to_str().unwrap(),
        "Accept-Language, Cookie"
    );

    let etag = hdrs_multi_pb.get(ETAG).unwrap().to_str().unwrap().to_string();
    let (status_304, hdrs_304, _) =
        run_layout_req(route, None, Some("pb"), &[("if-none-match", &etag)]).await;
    assert_eq!(status_304, axum::http::StatusCode::NOT_MODIFIED);
    assert_eq!(
        hdrs_304.get(axum::http::header::VARY).unwrap().to_str().unwrap(),
        "Accept-Language, Cookie"
    );

    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn m1_2_cache_and_etag_isolation_across_locales() {
    crate::config::set_test_app_config_override(Some(multi_locale_app_config()));
    let route = "zz_m1_2_cache_isolation";
    cache_test_screen(route, None, None, true);

    // Request 1: English ("en" / "ltr")
    let (status_en, hdrs_en, body_en) = run_layout_req(route, Some("en"), None, &[]).await;
    assert_eq!(status_en, axum::http::StatusCode::OK);
    let etag_en = hdrs_en.get(ETAG).unwrap().to_str().unwrap().to_string();
    let html_en = String::from_utf8(body_en).unwrap();
    assert!(html_en.contains(">en<"), "HTML for en must render sys.locale=en: {html_en}");
    assert!(html_en.contains(">ltr<"), "HTML for en must render sys.dir=ltr: {html_en}");

    // Request 2: Arabic ("ar" / "rtl") on the same cached route, even sending ETag from "en"
    let (status_ar, hdrs_ar, body_ar) =
        run_layout_req(route, Some("ar"), None, &[("if-none-match", &etag_en)]).await;
    assert_eq!(
        status_ar,
        axum::http::StatusCode::OK,
        "ETag from locale 'en' must not 304 when negotiating 'ar'"
    );
    let etag_ar = hdrs_ar.get(ETAG).unwrap().to_str().unwrap().to_string();
    assert_ne!(etag_en, etag_ar, "ETags for distinct locales must differ");
    let html_ar = String::from_utf8(body_ar).unwrap();
    assert!(html_ar.contains(">ar<"), "HTML for ar must render sys.locale=ar: {html_ar}");
    assert!(html_ar.contains(">rtl<"), "HTML for ar must render sys.dir=rtl: {html_ar}");

    // Request 3: Revalidating "ar" with `etag_ar` hits 304
    let (status_ar_304, _, _) =
        run_layout_req(route, Some("ar"), None, &[("if-none-match", &etag_ar)]).await;
    assert_eq!(status_ar_304, axum::http::StatusCode::NOT_MODIFIED);

    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn m1_3_ssr_document_lang_dir_ae_system_and_hreflang() {
    let mut cfg = multi_locale_app_config();
    cfg.site_url = "https://aether.example".to_string();
    crate::config::set_test_app_config_override(Some(cfg));

    let route = "zz_m1_3_ssr_doc";
    cache_test_screen(route, None, None, false);

    let (status, _, body) = run_layout_req(route, Some("ar-EG"), None, &[]).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains(r#"<html lang="ar" dir="rtl""#), "HTML: {html}");
    assert!(html.contains(r#""locale":"ar","dir":"rtl""#), "HTML: {html}");
    assert!(
        html.contains(
            r#"<link rel="alternate" hreflang="ar" href="https://aether.example/zz_m1_3_ssr_doc?lang=ar">"#
        ),
        "HTML: {html}"
    );
    assert!(
        html.contains(
            r#"<link rel="alternate" hreflang="x-default" href="https://aether.example/zz_m1_3_ssr_doc">"#
        ),
        "HTML: {html}"
    );

    // Screen-pinned language tag
    let pinned_route = "zz_m1_3_ssr_pinned";
    cache_test_screen(pinned_route, Some("ja-JP"), None, false);
    let (status_p, _, body_p) = run_layout_req(pinned_route, Some("en"), None, &[]).await;
    assert_eq!(status_p, axum::http::StatusCode::OK);
    let html_p = String::from_utf8(body_p).unwrap();
    assert!(html_p.contains(r#"<html lang="ja-JP" dir="ltr""#), "HTML: {html_p}");
    assert!(html_p.contains(r#""locale":"en","dir":"ltr","lang":"ja-JP""#), "HTML: {html_p}");

    crate::config::set_test_app_config_override(None);
}

#[test]
fn reusable_artifacts_matches_default_locale_and_screen_pins() {
    use std::sync::Arc;
    crate::config::set_test_app_config_override(Some(crate::config::AppConfig::default()));
    let mut art = aether_web_ssr::CanonicalLayoutArtifacts::default();
    art.is_trusted = true;
    let arc_unpinned = Arc::new(art.clone());
    let unpinned = ScreenPins::default();
    let pinned = ScreenPins { lang: Some("ja-JP".to_string()), dir: Some(Direction::Ltr) };

    assert!(reusable_artifacts(Some(arc_unpinned.clone()), true, true, &unpinned).is_some());
    assert!(reusable_artifacts(Some(arc_unpinned.clone()), true, false, &unpinned).is_none());
    assert!(reusable_artifacts(Some(arc_unpinned), true, true, &pinned).is_none());

    art.language_tag = Some("ja-JP".to_string());
    art.layout_direction = Some("ltr".to_string());
    let arc_pinned = Arc::new(art);
    assert!(reusable_artifacts(Some(arc_pinned.clone()), true, true, &pinned).is_some());
    assert!(reusable_artifacts(Some(arc_pinned), true, false, &pinned).is_none());
    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn m5_3b_screen_messages_swapped_per_locale_with_cldr_and_default_fallback() {
    use aether_common::{I18nMessage, I18nToken};
    use aether_web_ssr::ProtoParse as _;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    let cfg: crate::config::AppConfig = serde_json::from_value(serde_json::json!({
        "i18n": {
            "default_locale": "en",
            "supported_locales": ["en", "fr", "es", "es-419", "en-XA", "ar-XB"]
        }
    }))
    .unwrap();
    crate::config::set_test_app_config_override(Some(cfg));

    let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    raw_files.entry("en".to_string()).or_default().insert(
        "translation".to_string(),
        r#"{"greeting":"Hello {{name}}","only_in_en":"English only","regional_key":"Default regional"}"#.to_string(),
    );
    raw_files
        .entry("fr".to_string())
        .or_default()
        .insert("translation".to_string(), r#"{"greeting":"Bonjour {{name}}"}"#.to_string());
    raw_files.entry("es".to_string()).or_default().insert(
        "translation".to_string(),
        r#"{"greeting":"Hola {{name}}","regional_key":"Hola España"}"#.to_string(),
    );
    raw_files.entry("es-419".to_string()).or_default().insert(
        "translation".to_string(),
        r#"{"greeting":"Hola Latinoamérica {{name}}"}"#.to_string(),
    );

    let bundle = aether_i18n_catalog::CatalogBundle::from_locale_json_map(
        "en",
        &[
            "en".to_string(),
            "fr".to_string(),
            "es".to_string(),
            "es-419".to_string(),
            "en-XA".to_string(),
            "ar-XB".to_string(),
        ],
        &raw_files,
    );
    crate::config::set_test_catalog_bundle_override(Some(Arc::new(bundle)));

    let route = "zz_m5_3b_messages";
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_lfh(format!("lfh_{route}"));
    root.set_type(layout_rust_proto::NodeType::Box);
    screen.set_root(root);

    let mut default_msgs = BTreeMap::new();
    default_msgs.insert(
        "greeting".to_string(),
        I18nMessage::new(vec![
            I18nToken::Literal("Hello ".to_string()),
            I18nToken::Arg("name".to_string()),
        ]),
    );
    default_msgs.insert("only_in_en".to_string(), I18nMessage::literal("English only"));
    default_msgs.insert("regional_key".to_string(), I18nMessage::literal("Default regional"));
    aether_literal_json::set_screen_messages(&mut screen, &default_msgs);

    let vt_bytes = screen.serialize().unwrap().to_vec();
    let mut resp_proto = layout_rust_proto::LayoutResponse::new();
    resp_proto.set_lfh(format!("lfh_{route}"));
    resp_proto.set_visual_tree(vt_bytes);
    resp_proto.set_dynamic_state(b"{}".to_vec());

    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp_proto),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: Arc::default(),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    {
        let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(format!("/{route}"), entry);
    }

    // 1. Default locale ("en") keeps base LFH and English messages
    let (status_en, _, body_en) = run_layout_req(route, Some("en"), Some("pb"), &[]).await;
    assert_eq!(status_en, axum::http::StatusCode::OK);
    let resp_en = layout_rust_proto::LayoutResponse::parse(&body_en).unwrap();
    assert_eq!(resp_en.lfh().to_str().unwrap(), format!("lfh_{route}"));
    let screen_en = layout_rust_proto::UIScreen::parse(resp_en.visual_tree()).unwrap();
    let msgs_en = aether_literal_json::screen_messages_to_map(&screen_en.as_view());
    assert_eq!(
        msgs_en.get("greeting"),
        Some(&I18nMessage::new(vec![
            I18nToken::Literal("Hello ".to_string()),
            I18nToken::Arg("name".to_string()),
        ]))
    );

    // 2. French ("fr") swaps `greeting`, falls back `only_in_en` to English, and suffixes LFH
    // Sending the English LFH (`X-Aether-LFH: lfh_<route>`) must NOT deduplicate `fr`.
    let (status_fr, _, body_fr) =
        run_layout_req(route, Some("fr"), Some("pb"), &[("x-aether-lfh", &format!("lfh_{route}"))])
            .await;
    assert_eq!(
        status_fr,
        axum::http::StatusCode::OK,
        "English LFH must not deduplicate French layout"
    );
    let resp_fr = layout_rust_proto::LayoutResponse::parse(&body_fr).unwrap();
    assert_eq!(resp_fr.lfh().to_str().unwrap(), format!("lfh_{route}_fr"));
    let screen_fr = layout_rust_proto::UIScreen::parse(resp_fr.visual_tree()).unwrap();
    let msgs_fr = aether_literal_json::screen_messages_to_map(&screen_fr.as_view());
    assert_eq!(
        msgs_fr.get("greeting"),
        Some(&I18nMessage::new(vec![
            I18nToken::Literal("Bonjour ".to_string()),
            I18nToken::Arg("name".to_string()),
        ]))
    );
    assert_eq!(
        msgs_fr.get("only_in_en"),
        Some(&I18nMessage::literal("English only")),
        "Untranslated key in fr must fall back to default_locale (en)"
    );

    // 3. Sending the French LFH (`X-Aether-LFH: lfh_<route>_fr`) for `fr` hits 304 Not Modified
    let (status_fr_hit, _, _) = run_layout_req(
        route,
        Some("fr"),
        Some("pb"),
        &[("x-aether-lfh", &format!("lfh_{route}_fr"))],
    )
    .await;
    assert_eq!(status_fr_hit, axum::http::StatusCode::NOT_MODIFIED);

    // 4. CLDR parent fallback: `es-419` overrides `greeting`, inherits `regional_key` from `es`,
    // and falls back `only_in_en` to `en`.
    let (status_es419, _, body_es419) =
        run_layout_req(route, Some("es-419"), Some("pb"), &[]).await;
    assert_eq!(status_es419, axum::http::StatusCode::OK);
    let resp_es419 = layout_rust_proto::LayoutResponse::parse(&body_es419).unwrap();
    assert_eq!(resp_es419.lfh().to_str().unwrap(), format!("lfh_{route}_es-419"));
    let screen_es419 = layout_rust_proto::UIScreen::parse(resp_es419.visual_tree()).unwrap();
    let msgs_es419 = aether_literal_json::screen_messages_to_map(&screen_es419.as_view());
    assert_eq!(
        msgs_es419.get("greeting"),
        Some(&I18nMessage::new(vec![
            I18nToken::Literal("Hola Latinoamérica ".to_string()),
            I18nToken::Arg("name".to_string()),
        ]))
    );
    assert_eq!(msgs_es419.get("regional_key"), Some(&I18nMessage::literal("Hola España")));
    assert_eq!(msgs_es419.get("only_in_en"), Some(&I18nMessage::literal("English only")));

    // 5. Pseudo-locales `en-XA` and `ar-XB`
    let (_, _, body_xa) = run_layout_req(route, Some("en-XA"), Some("pb"), &[]).await;
    let resp_xa = layout_rust_proto::LayoutResponse::parse(&body_xa).unwrap();
    assert_eq!(resp_xa.lfh().to_str().unwrap(), format!("lfh_{route}_en-XA"));
    let screen_xa = layout_rust_proto::UIScreen::parse(resp_xa.visual_tree()).unwrap();
    let msgs_xa = aether_literal_json::screen_messages_to_map(&screen_xa.as_view());
    let xa_greeting = msgs_xa.get("greeting").unwrap();
    assert!(
        matches!(xa_greeting.tokens.first(), Some(I18nToken::Literal(s)) if s.starts_with('[')),
        "en-XA message must start with '[': {xa_greeting:?}"
    );
    assert!(
        xa_greeting.tokens.contains(&I18nToken::Arg("name".to_string())),
        "en-XA message must preserve placeholder {{name}}: {xa_greeting:?}"
    );

    crate::config::set_test_catalog_bundle_override(None);
    crate::config::set_test_app_config_override(None);
}

#[tokio::test]
async fn host_os_detection_stamps_data_os_and_accept_ch_while_preserving_web_platform() {
    let route = "zz_host_os_ssr";
    cache_test_screen(route, None, None, false);

    let (status, hdrs, body) =
        run_layout_req(route, None, None, &[("sec-ch-ua-platform", "\"macOS\"")]).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(hdrs.get("accept-ch").and_then(|v| v.to_str().ok()), Some("Sec-CH-UA-Platform"));
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains(r#"data-os="macos""#), "HTML must stamp data-os=\"macos\": {html}");
    assert!(
        html.contains(r#""platform":"web","os":"macos""#),
        "__AE_SYSTEM__ must keep platform=web and set os=macos: {html}"
    );
    assert!(
        !html.contains("platform-macos"),
        "Web HTML must not stamp class=platform-macos from Sec-CH-UA-Platform: {html}"
    );
}

#[tokio::test]
async fn dev_mode_ssr_excludes_diagnostics_from_ae_state_while_preserving_workspace_diagnostics() {
    use std::collections::HashMap;
    use std::sync::Arc;
    let route = "zz_dev_no_diag_in_ssr";
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_lfh(format!("lfh_{route}"));
    root.set_type(layout_rust_proto::NodeType::Box);
    screen.set_root(root);
    let vt_bytes = screen.serialize().unwrap().to_vec();

    let mut resp_proto = layout_rust_proto::LayoutResponse::new();
    resp_proto.set_lfh(format!("lfh_{route}"));
    resp_proto.set_visual_tree(vt_bytes.clone());
    resp_proto.set_dynamic_state(br#"{"count":1}"#.to_vec());

    let reg =
        aether_web_ssr::FrozenAtomicRegistry::new(aether_web_ssr::CompilationMode::Development);
    let precomputed = aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
        &vt_bytes,
        route,
        "",
        "",
        r#"{"count":1}"#,
        true,
        &reg,
        false,
    )
    .ok()
    .map(|mut art| {
        apply_route_trust(&mut art, false);
        Arc::new(art)
    });

    let diags: Arc<[serde_json::Value]> = vec![serde_json::json!({
        "code": "AE4001",
        "severity": "suggestion",
        "title": "Accessibility suggestion",
        "message": "Provide an explicit aria-label"
    })]
    .into();

    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp_proto),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: precomputed,
        diagnostics: Arc::clone(&diags),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    {
        let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(format!("/{route}"), entry);
    }

    let state = test_server_state();
    assert_eq!(state.mode, "development");

    let (status, _, body) = run_layout_req(route, None, None, &[]).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    assert!(
        html.contains(r#"<script id="__AE_STATE__" type="application/json">{"count":1}</script>"#),
        "Dev SSR HTML must emit production-identical __AE_STATE__ without compiler diagnostics: {html}"
    );
    assert!(
        !html.contains("AE4001"),
        "Dev SSR HTML must not embed compiler diagnostics in __AE_STATE__: {html}"
    );

    let summary = crate::diagnostics::resolve_route_diagnostics(&state, route);
    assert_eq!(summary.total_findings, 1);
    assert_eq!(summary.diagnostics[0]["code"], "AE4001");
}

#[tokio::test]
async fn apply_route_trust_stamps_allowed_rpcs_and_invalidates_stale_cache() {
    use std::sync::Arc;
    // Cache the screen under empty `allowed_rpc` first so `precomputed_artifacts` holds `[]`.
    crate::config::set_test_app_config_override(Some(crate::config::AppConfig::default()));
    let route = "zz_jit_allowed_rpcs";
    cache_test_screen(route, None, None, false);

    // Update `sandbox.allowed_rpc` in config: `reusable_artifacts` must reject the stale
    // precomputed artifacts and re-render with the active allowlist.
    let cfg: crate::config::AppConfig = serde_json::from_value(serde_json::json!({
        "sandbox": {
            "allowed_rpc": ["/api/a2ui", "/api/orders/*"]
        }
    }))
    .unwrap();
    crate::config::set_test_app_config_override(Some(cfg));

    let mut art = artifacts();
    apply_route_trust(&mut art, false);
    assert_eq!(art.allowed_rpcs, vec!["/api/a2ui".to_string(), "/api/orders/*".to_string()]);
    let pins = ScreenPins { lang: None, dir: None };
    assert!(reusable_artifacts(Some(Arc::new(art.clone())), false, true, &pins).is_some());
    art.allowed_rpcs = vec!["/stale".to_string()];
    assert!(reusable_artifacts(Some(Arc::new(art)), false, true, &pins).is_none());

    let (status, _, body) = run_layout_req(route, None, None, &[]).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    assert!(
        html.contains(r#""allowed_rpc":["/api/a2ui","/api/orders/*"]"#),
        "SSR HTML must stamp sandbox.allowed_rpc into __AE_SYSTEM__: {html}"
    );

    crate::config::set_test_app_config_override(None);
}
