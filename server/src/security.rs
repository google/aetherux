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

//! security.rs
//! Defense-in-depth HTTP security headers and advisory locking.

use std::sync::Arc;

use aether_web_ssr::csp;
use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::aether_log;

pub async fn security_headers_middleware(
    State(state): State<crate::state::ServerState>,
    req: Request,
    next: Next,
) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();

    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers
        .insert(header::HeaderName::from_static("x-xss-protection"), HeaderValue::from_static("0"));
    // Only a dev server identifies its run; a production server has no developer host to pair
    // with, and stamping every response would only fingerprint the process.
    if let Some(token) = crate::state::dev_pairing_token(&state) {
        if let Ok(value) = HeaderValue::from_str(token) {
            headers.insert(header::HeaderName::from_static("x-aether-token"), value);
        }
    }

    res
}

/// A page's Content Security Policy computed ahead of time (without the dev
/// `report-uri`), attached as a response extension by handlers that serve
/// bytes the CSP middleware cannot read -- e.g. precompressed dist HTML. The
/// static cache computes it once when it loads a page, never per request.
#[derive(Clone, Debug)]
pub struct PrecomputedCsp(pub Arc<str>);

/// Upper bound on a dynamic HTML body the CSP middleware will buffer to hash.
const CSP_MAX_HTML_BYTES: usize = 32 * 1024 * 1024;

/// Aether Studio is a development workbench, not an Aether page; it gets no
/// page policy.
fn is_studio_path(path: &str) -> bool {
    path == "/_aether/studio" || path.starts_with("/_aether/studio/")
}

fn is_html(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim_start().to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false)
}

/// Header value for `base_policy`, adding the violation report endpoint in
/// development mode.
pub fn csp_header_value(base_policy: &str, is_dev: bool) -> Option<HeaderValue> {
    let value = if is_dev {
        let base = if base_policy.ends_with("trusted-types aether") {
            format!("{base_policy} goog#html")
        } else {
            base_policy.to_string()
        };
        format!("{base}; report-uri {}", csp::DEV_REPORT_PATH)
    } else {
        base_policy.to_string()
    };
    HeaderValue::from_str(&value).ok()
}

/// Sets the enforcing `Content-Security-Policy` on every HTML page.
///
/// An SSR page declares its policy in a `<head>` meta tag, computed from the
/// scripts SSR emitted (see `aether_web_ssr::csp`); the header repeats it, plus
/// the report endpoint in development. HTML that did not come from SSR gets a
/// policy hashed from its inline scripts. Handlers that serve precompressed
/// HTML attach a [`PrecomputedCsp`] (computed once when the static cache loads
/// the page). Runs inside the compression middleware, so bodies it sees are
/// uncompressed unless a handler encoded them.
pub async fn csp_middleware(
    State(state): State<crate::state::ServerState>,
    req: Request,
    next: Next,
) -> Response {
    let skip = is_studio_path(req.uri().path());
    let res = next.run(req).await;
    if skip {
        return res;
    }
    apply_csp(res, state.mode == "development").await
}

async fn apply_csp(res: Response, is_dev: bool) -> Response {
    let header_name = header::CONTENT_SECURITY_POLICY;
    if matches!(res.status(), StatusCode::NOT_MODIFIED | StatusCode::NO_CONTENT)
        || !is_html(res.headers())
        || res.headers().contains_key(&header_name)
    {
        return res;
    }
    if let Some(pre) = res.extensions().get::<PrecomputedCsp>().cloned() {
        let mut res = res;
        if let Some(v) = csp_header_value(&pre.0, is_dev) {
            res.headers_mut().insert(header_name, v);
        }
        return res;
    }
    if res.headers().contains_key(header::CONTENT_ENCODING) {
        // Encoded bytes without a precomputed policy: nothing to hash.
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let bytes: Bytes = match axum::body::to_bytes(body, CSP_MAX_HTML_BYTES).await {
        Ok(b) => b,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "response too large").into_response(),
    };
    let html = String::from_utf8_lossy(&bytes);
    let base = csp::policy_for_page(&html, None);
    if let Some(v) = csp_header_value(&base, is_dev) {
        parts.headers.insert(header_name, v);
    }
    Response::from_parts(parts, Body::from(bytes))
}

/// Maximum accepted size of one CSP violation report.
pub const CSP_REPORT_MAX_BYTES: usize = 64 * 1024;

/// `POST /_aether/api/dev/csp-report`: logs Content Security Policy violation
/// reports in development mode (404 otherwise). Accepts the legacy
/// `application/csp-report` body (`{"csp-report": {...}}`) and Reporting API
/// arrays (`[{"body": {...}}]`).
pub async fn handle_dev_csp_report(
    State(state): State<crate::state::ServerState>,
    body: Bytes,
) -> Response {
    if state.mode != "development" {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    for line in describe_csp_reports(&body) {
        aether_log!("🛡️  [CSP] {}", line);
    }
    StatusCode::NO_CONTENT.into_response()
}

fn describe_csp_reports(body: &[u8]) -> Vec<String> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(body) else {
        return vec![format!("unparseable report ({} bytes)", body.len())];
    };
    let reports: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(items) => {
            items.iter().map(|i| i.get("body").unwrap_or(i)).collect()
        }
        other => vec![other.get("csp-report").unwrap_or(other)],
    };
    reports
        .into_iter()
        .map(|r| {
            let field = |a: &str, b: &str| {
                r.get(a).or_else(|| r.get(b)).and_then(|v| v.as_str()).unwrap_or("?").to_string()
            };
            format!(
                "{} blocked {} on {} (line {})",
                field("effective-directive", "effectiveDirective"),
                field("blocked-uri", "blockedURL"),
                field("document-uri", "documentURL"),
                r.get("line-number")
                    .or_else(|| r.get("lineNumber"))
                    .map_or("?".to_string(), |v| v.to_string()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_response(body: &str) -> Response {
        ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body.to_string()).into_response()
    }

    #[tokio::test]
    async fn html_gets_hashed_report_only_policy() {
        let res = apply_csp(html_response("<script>hello world</script>"), false).await;
        let v = res.headers().get(csp::HEADER).unwrap().to_str().unwrap().to_string();
        assert!(v.contains("'sha256-uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek='"), "{v}");
        assert!(!v.contains("report-uri"));
        let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"<script>hello world</script>");
    }

    #[tokio::test]
    async fn ssr_meta_policy_is_lifted_into_the_header() {
        let page = format!(
            "<html><head>{}</head><body><script>injected()</script></body></html>",
            csp::meta_tag("script-src 'self' 'sha256-abc'")
        );
        let res = apply_csp(html_response(&page), false).await;
        // The declared policy, not one hashed from whatever the body holds.
        assert_eq!(
            res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "script-src 'self' 'sha256-abc'"
        );
    }

    #[tokio::test]
    async fn dev_adds_report_uri_and_precomputed_wins() {
        let mut res = html_response("<script>ignored</script>");
        res.extensions_mut().insert(PrecomputedCsp(Arc::from("script-src 'self'")));
        let res = apply_csp(res, true).await;
        assert_eq!(
            res.headers().get(csp::HEADER).unwrap(),
            "script-src 'self'; report-uri /_aether/api/dev/csp-report"
        );
    }

    #[tokio::test]
    async fn non_html_and_encoded_html_are_untouched() {
        let json = ([(header::CONTENT_TYPE, "application/json")], "{}").into_response();
        assert!(apply_csp(json, true).await.headers().get(csp::HEADER).is_none());
        let mut encoded = html_response("x");
        encoded.headers_mut().insert(header::CONTENT_ENCODING, HeaderValue::from_static("br"));
        assert!(apply_csp(encoded, true).await.headers().get(csp::HEADER).is_none());
    }

    #[test]
    fn studio_paths_are_exempt() {
        assert!(!is_studio_path("/_aether"));
        assert!(is_studio_path("/_aether/studio"));
        assert!(is_studio_path("/_aether/studio/app.js"));
        assert!(!is_studio_path("/_aether/scripts/routes/index.12345678.js"));
        assert!(!is_studio_path("/docs"));
    }

    #[test]
    fn describes_both_report_formats() {
        let legacy = br#"{"csp-report":{"document-uri":"http://x/","effective-directive":"script-src-elem","blocked-uri":"inline","line-number":3}}"#;
        assert_eq!(
            describe_csp_reports(legacy),
            vec!["script-src-elem blocked inline on http://x/ (line 3)"]
        );
        let modern = br#"[{"type":"csp-violation","body":{"documentURL":"http://x/","effectiveDirective":"require-trusted-types-for","blockedURL":"trusted-types-sink"}}]"#;
        assert_eq!(
            describe_csp_reports(modern),
            vec!["require-trusted-types-for blocked trusted-types-sink on http://x/ (line ?)"]
        );
    }
}
