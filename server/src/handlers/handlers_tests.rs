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
use axum::http::{HeaderMap, HeaderValue};

#[test]
fn test_is_mobile_native_client_detection() {
    // 1. Android Native (Jetpack Compose SDK) via X-Aether-Client header
    let mut h1 = HeaderMap::new();
    h1.insert("x-aether-client", HeaderValue::from_static("native"));
    assert!(is_mobile_native_client(&h1, None));

    // 2. Android Native via Protobuf Accept
    let mut h2 = HeaderMap::new();
    h2.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("application/x-protobuf, application/octet-stream"),
    );
    assert!(is_mobile_native_client(&h2, None));

    // 3. Android Native via Dalvik User-Agent
    let mut h3 = HeaderMap::new();
    h3.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Build/UD1A.230803.041)",
        ),
    );
    assert!(is_mobile_native_client(&h3, None));

    // 4. iOS Native (SwiftUI SDK) via CFNetwork User-Agent
    let mut h4 = HeaderMap::new();
    h4.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static("AetherApp/1.0 CFNetwork/1496.0.7 Darwin/23.5.0"),
    );
    assert!(is_mobile_native_client(&h4, None));

    // 5. Mobile Web: Chrome on Android MUST NOT be classified as native
    let mut h_chrome_android = HeaderMap::new();
    h_chrome_android.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Mobile Safari/537.36",
        ),
    );
    h_chrome_android.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    );
    assert!(!is_mobile_native_client(&h_chrome_android, None));

    // 6. Mobile Web: Safari on iOS MUST NOT be classified as native
    let mut h_safari_ios = HeaderMap::new();
    h_safari_ios.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1",
        ),
    );
    h_safari_ios.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    );
    assert!(!is_mobile_native_client(&h_safari_ios, None));

    // 7. Desktop Web: Chrome on macOS MUST NOT be classified as native
    let mut h_desktop = HeaderMap::new();
    h_desktop.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36",
        ),
    );
    assert!(!is_mobile_native_client(&h_desktop, None));

    // 8. Explicit query overrides
    let empty = HeaderMap::new();
    assert!(is_mobile_native_client(&empty, Some("native")));
    assert!(!is_mobile_native_client(&empty, Some("web")));
}

#[test]
fn test_ssr_dict_suppression_for_native_client() {
    let artifacts = aether_web_ssr::CanonicalLayoutArtifacts {
        shell_root_html: r#"<div id="__ae_root__">Hello World</div>"#.to_string(),
        ..Default::default()
    };

    // Web client: compression_dictionary = true -> <link rel="compression-dictionary"> included
    let (web_html, _, _, _) = crate::jit::web::build_web_html_chunks_from_artifacts(
        &artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        true, // advertise_dict = true
    );
    assert!(web_html
        .contains(r#"<link rel="compression-dictionary" href="/_aether/dict/aether_v1.dict">"#));

    // Mobile Native client: compression_dictionary = false -> <link
    // rel="compression-dictionary"> omitted
    let (native_html, _, _, _) = crate::jit::web::build_web_html_chunks_from_artifacts(
        &artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        false, // advertise_dict = false
    );
    assert!(!native_html.contains("compression-dictionary"));
}

#[test]
fn test_static_html_dict_link_stripping_for_native_client() {
    let raw_html = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="/_aether/styles/aether.123.css"><link rel="compression-dictionary" href="/_aether/dict/aether_v1.dict"></head><body><h1>Doc</h1></body></html>"#;
    let mut native_headers = HeaderMap::new();
    native_headers.insert("x-aether-client", HeaderValue::from_static("native"));

    assert!(is_mobile_native_client(&native_headers, None));
    let stripped = strip_compression_dictionary_links(raw_html);
    assert!(!stripped.contains("compression-dictionary"));
    assert!(stripped.contains("aether.123.css"));
    assert!(stripped.contains("<h1>Doc</h1>"));
    // A build under a base path prefixes the dictionary's URL.
    let based = raw_html.replace("/_aether/dict/", "/apps/demo/_aether/dict/");
    assert_eq!(strip_compression_dictionary_links(&based), stripped);
}

#[test]
fn test_wants_markdown_and_doc_alternate_link() {
    let empty = HeaderMap::new();
    assert!(!layout::wants_markdown(None, &empty));
    assert!(layout::wants_markdown(Some("md"), &empty));
    assert!(layout::wants_markdown(Some("markdown"), &empty));

    let mut accept_md = HeaderMap::new();
    accept_md.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/markdown, text/html;q=0.8"),
    );
    assert!(layout::wants_markdown(None, &accept_md));

    let mut accept_html = HeaderMap::new();
    accept_html.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml"),
    );
    assert!(!layout::wants_markdown(None, &accept_html));

    let doc_artifacts = aether_web_ssr::CanonicalLayoutArtifacts {
        route: "/docs/quickstart".to_string(),
        lfh: aether_common::lfh(b"doc"),
        shell_root_html: r#"<div id="__ae_root__">Doc</div>"#.to_string(),
        ..Default::default()
    };
    let (doc_html, _, _, _) = crate::jit::web::build_web_html_chunks_for_page(
        &doc_artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        false,
        true,
        false,
        Some(vec!["en-US".to_string()]),
    );
    assert!(doc_html.contains(
        r#"<link rel="alternate" type="text/markdown" href="/docs/quickstart?format=md">"#
    ));
}
