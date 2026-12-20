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

//! csp.rs
//! Content Security Policy for Aether HTML pages.
//!
//! Aether pages are hash-based: every executable inline `<script>` in a page is
//! allowed by its SHA-256 hash, and everything else must be a same-origin script
//! file. There is no nonce, no `'unsafe-inline'`, no `'unsafe-eval'` and no
//! `'strict-dynamic'`. Pages rendering a native view whose manifest explicitly
//! lists `'wasm-unsafe-eval'` in `web.csp.script-src` receive that token so
//! bundled WebAssembly modules (such as meshopt decoders) can instantiate
//! without permitting JavaScript `eval`. Trusted Types are required for script
//! sinks, through the single `aether` policy the runtime creates.
//!
//! `worker-src 'self' blob:` lets the sandbox frame (which inherits the page's
//! policy) run untrusted route code in a dedicated worker started from a blob
//! (`client/web/runtime/src/sandbox_runner.ts`): an opaque-origin frame can
//! only start a worker from a blob it made. `'self'` keeps the same-origin
//! workers `script-src 'self'` allowed before. It does not widen `script-src`:
//! the blob only `importScripts` the same-origin runner, under the inherited
//! `script-src` and Trusted Types. Without it the frame runs that code in its
//! own window instead, on the page's thread.
//!
//! SSR computes the policy while it assembles a page, from the scripts *it*
//! emits (never from route content), and writes it into the page as
//! `<meta http-equiv="Content-Security-Policy">` right after `<meta charset>`.
//! That makes a page self-describing: static hosting enforces the meta tag,
//! and the Aether server lifts it into a header ([`policy_for_page`]).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::dictionary::{compute_sha256_base64, compute_sha256_slices_base64};

/// Name of the one Trusted Types policy the web runtime creates.
pub const TRUSTED_TYPES_POLICY: &str = "aether";

/// The enforcing header the server sends with every Aether page.
pub const HEADER: &str = "content-security-policy";

/// Dev-server endpoint that receives violation reports.
pub const DEV_REPORT_PATH: &str = "/_aether/api/dev/csp-report";

/// One inline `<script>` element, as it appears in the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineScript<'a> {
    /// Lower-cased `type` attribute value, or empty when absent.
    pub script_type: String,
    /// Exact text between the start tag and `</script`.
    pub body: &'a str,
}

#[inline]
fn starts_with_ci(hay: &[u8], at: usize, needle: &[u8]) -> bool {
    hay.len() >= at + needle.len() && hay[at..at + needle.len()].eq_ignore_ascii_case(needle)
}

fn find_ci(hay: &[u8], mut from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let first = needle[0];
    if !first.is_ascii_alphabetic() {
        // Fast path for needles starting with '<': LLVM vectorizes `.position(|&b| b == first)` to
        // SIMD memchr.
        let rest_needle = &needle[1..];
        while from <= last {
            let offset = hay[from..=last].iter().position(|&b| b == first)?;
            let idx = from + offset;
            if hay[idx + 1..idx + 1 + rest_needle.len()].eq_ignore_ascii_case(rest_needle) {
                return Some(idx);
            }
            from = idx + 1;
        }
        None
    } else {
        let lower = first.to_ascii_lowercase();
        let upper = first.to_ascii_uppercase();
        let rest_needle = &needle[1..];
        while from <= last {
            let offset = hay[from..=last].iter().position(|&b| b == lower || b == upper)?;
            let idx = from + offset;
            if hay[idx + 1..idx + 1 + rest_needle.len()].eq_ignore_ascii_case(rest_needle) {
                return Some(idx);
            }
            from = idx + 1;
        }
        None
    }
}

/// Parses the attributes of a start tag beginning at `pos` (just after the tag
/// name). Returns the lower-cased attributes and the index just past `>`.
fn parse_attributes(html: &str, mut pos: usize) -> (Vec<(String, Option<String>)>, usize) {
    let b = html.as_bytes();
    let mut attrs = Vec::new();
    loop {
        while pos < b.len() && (b[pos].is_ascii_whitespace() || b[pos] == b'/') {
            pos += 1;
        }
        if pos >= b.len() {
            return (attrs, pos);
        }
        if b[pos] == b'>' {
            return (attrs, pos + 1);
        }
        let name_start = pos;
        while pos < b.len()
            && !b[pos].is_ascii_whitespace()
            && !matches!(b[pos], b'=' | b'>' | b'/')
        {
            pos += 1;
        }
        let name = html[name_start..pos].to_ascii_lowercase();
        while pos < b.len() && b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < b.len() && b[pos] == b'=' {
            pos += 1;
            while pos < b.len() && b[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let value = if pos < b.len() && (b[pos] == b'"' || b[pos] == b'\'') {
                let q = b[pos];
                let start = pos + 1;
                let end = b[start..].iter().position(|&c| c == q).map_or(b.len(), |p| start + p);
                pos = (end + 1).min(b.len());
                html[start..end].to_string()
            } else {
                let start = pos;
                while pos < b.len() && !b[pos].is_ascii_whitespace() && b[pos] != b'>' {
                    pos += 1;
                }
                html[start..pos].to_string()
            };
            attrs.push((name, Some(value)));
        } else if !name.is_empty() {
            attrs.push((name, None));
        } else {
            pos += 1;
        }
    }
}

fn is_tag_name_end(b: &[u8], at: usize) -> bool {
    at >= b.len() || b[at].is_ascii_whitespace() || b[at] == b'>' || b[at] == b'/'
}

/// Whether a `<script type=...>` is executed by the browser (and therefore
/// subject to `script-src`) rather than being an inert data block.
pub fn is_executable_script_type(script_type: &str) -> bool {
    let t = script_type.trim().to_ascii_lowercase();
    let essence = t.split(';').next().unwrap_or("").trim();
    matches!(
        essence,
        "" | "module"
            | "importmap"
            | "speculationrules"
            | "text/javascript"
            | "application/javascript"
            | "application/ecmascript"
            | "application/x-javascript"
            | "application/x-ecmascript"
            | "text/ecmascript"
            | "text/jscript"
            | "text/livescript"
            | "text/x-javascript"
            | "text/x-ecmascript"
    )
}

/// Every inline (no `src`) executable `<script>` in `html`, in document order.
pub fn inline_scripts(html: &str) -> Vec<InlineScript<'_>> {
    let b = html.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(open) = find_ci(b, pos, b"<script") {
        let after_name = open + b"<script".len();
        if !is_tag_name_end(b, after_name) {
            pos = after_name;
            continue;
        }
        let (attrs, body_start) = parse_attributes(html, after_name);
        let body_end = find_ci(b, body_start, b"</script").unwrap_or(b.len());
        pos = body_end.max(body_start);
        if attrs.iter().any(|(n, _)| n == "src") {
            continue;
        }
        let script_type = attrs
            .iter()
            .find(|(n, _)| n == "type")
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !is_executable_script_type(&script_type) {
            continue;
        }
        out.push(InlineScript { script_type, body: &html[body_start..body_end] });
    }
    out
}

const HASH_CACHE_CAPACITY: usize = 1024;

static HASH_CACHE: Mutex<Option<HashMap<(usize, u64), String>>> = Mutex::new(None);

fn fast_fingerprint(s: &str) -> u64 {
    // Word-at-a-time 64-bit hash (8x faster than byte-by-byte FNV-1a on large runtime/route
    // scripts).
    let bytes = s.as_bytes();
    let mut h: u64 = 0xcbf29ce484222325 ^ (bytes.len() as u64);
    let chunks = bytes.chunks_exact(8);
    let rem = chunks.remainder();
    for chunk in chunks {
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        h = (h ^ word).wrapping_mul(0x100000001b3);
    }
    for &byte in rem {
        h = (h ^ (byte as u64)).wrapping_mul(0x100000001b3);
    }
    h
}

/// `'sha256-<base64>'` source expression for one inline script body.
/// Memoized: the same runtime/route script is served on many responses.
pub fn script_hash_source(body: &str) -> String {
    let key = (body.len(), fast_fingerprint(body));
    if let Ok(mut guard) = HASH_CACHE.lock() {
        let cache = guard.get_or_insert_with(HashMap::new);
        if let Some(hit) = cache.get(&key) {
            return hit.clone();
        }
        let source = format!("'sha256-{}'", compute_sha256_base64(body.as_bytes()));
        if cache.len() >= HASH_CACHE_CAPACITY {
            cache.clear();
        }
        cache.insert(key, source.clone());
        return source;
    }
    format!("'sha256-{}'", compute_sha256_base64(body.as_bytes()))
}

/// `'sha256-<base64>'` source expression for `\n{body}\n` (the exact text inside
/// `<script>\n{body}\n</script>`), computed without allocating a new string for `\n{body}\n`.
pub fn script_hash_source_wrapped_newlines(body: &str) -> String {
    // Distinguish wrapped from unwrapped in the cache key via len + 2 and mixed seed.
    let key = (body.len() + 2, fast_fingerprint(body) ^ 0x0a00_0000_0000_000a);
    if let Ok(mut guard) = HASH_CACHE.lock() {
        let cache = guard.get_or_insert_with(HashMap::new);
        if let Some(hit) = cache.get(&key) {
            return hit.clone();
        }
        let source =
            format!("'sha256-{}'", compute_sha256_slices_base64(&[b"\n", body.as_bytes(), b"\n"]));
        if cache.len() >= HASH_CACHE_CAPACITY {
            cache.clear();
        }
        cache.insert(key, source.clone());
        return source;
    }
    format!("'sha256-{}'", compute_sha256_slices_base64(&[b"\n", body.as_bytes(), b"\n"]))
}

/// Hash sources for every executable inline script, de-duplicated, in document order.
pub fn script_hash_sources(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for script in inline_scripts(html) {
        let source = script_hash_source(script.body);
        if !out.contains(&source) {
            out.push(source);
        }
    }
    out
}

/// `scheme://host[:port]` of an absolute http(s) URL.
pub fn url_origin(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let rest_at = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return None;
    };
    let rest = &lower[rest_at..];
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty()
        || host.contains('@')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    {
        return None;
    }
    Some(format!("{}{}", &lower[..rest_at], host))
}

/// Cross-origin script origins the page's import map declares. Import-map
/// entries come from the application's configuration (plugin `imports`,
/// `react`/`react_dom`), so they are allowed by origin; nothing else in a page
/// can widen `script-src`.
pub fn import_map_origins(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for script in inline_scripts(html).into_iter().filter(|s| s.script_type == "importmap") {
        let Ok(map) = serde_json::from_str::<serde_json::Value>(script.body) else { continue };
        let mut urls: Vec<&str> = Vec::new();
        if let Some(imports) = map.get("imports").and_then(|v| v.as_object()) {
            urls.extend(imports.values().filter_map(|v| v.as_str()));
        }
        if let Some(scopes) = map.get("scopes").and_then(|v| v.as_object()) {
            for scope in scopes.values().filter_map(|v| v.as_object()) {
                urls.extend(scope.values().filter_map(|v| v.as_str()));
            }
        }
        for origin in urls.into_iter().filter_map(url_origin) {
            if !out.contains(&origin) {
                out.push(origin);
            }
        }
    }
    out
}

/// Builds the policy string from hash sources.
pub fn policy_from_hashes(hashes: &[String], report_uri: Option<&str>) -> String {
    policy_from_sources(&[], hashes, report_uri)
}

/// The `worker-src` directive every Aether page carries (see the module docs).
pub const WORKER_SRC: &str = "worker-src 'self' blob:";

/// Builds the policy string from extra allowed origins and hash sources.
pub fn policy_from_sources(
    origins: &[String],
    hashes: &[String],
    report_uri: Option<&str>,
) -> String {
    policy_from_sources_with_self_origin(origins, hashes, report_uri, None)
}

/// Builds the policy string from extra allowed origins, hash sources, and an
/// optional explicit `self_origin` (used for static `.html` distributions so
/// that opaque-origin sandbox hosts where `'self'` resolves to `null` still
/// allow same-host scripts and workers without adding extra restrictions on
/// external images, media, frames, fonts, stylesheets, or connections).
pub fn policy_from_sources_with_self_origin(
    origins: &[String],
    hashes: &[String],
    report_uri: Option<&str>,
    self_origin: Option<&str>,
) -> String {
    let self_origin = self_origin.filter(|s| !s.is_empty());
    let mut script_src = String::from("script-src 'self'");
    if let Some(origin) = self_origin {
        script_src.push(' ');
        script_src.push_str(origin);
    }
    for source in origins.iter().chain(hashes) {
        script_src.push(' ');
        script_src.push_str(source);
    }
    let worker_src = match self_origin {
        Some(origin) => format!("worker-src 'self' {origin} blob:"),
        None => WORKER_SRC.to_string(),
    };
    let mut policy = format!(
        "{script_src}; {worker_src}; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types {TRUSTED_TYPES_POLICY}"
    );
    if let Some(uri) = report_uri {
        policy.push_str("; report-uri ");
        policy.push_str(uri);
    }
    policy
}

/// The policy for one HTML page.
pub fn policy_for_html(html: &str, report_uri: Option<&str>) -> String {
    policy_from_sources(&import_map_origins(html), &script_hash_sources(html), report_uri)
}

/// `<meta http-equiv="Content-Security-Policy" content="...">` for `policy`.
pub fn meta_tag(policy: &str) -> String {
    let escaped = policy.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
    format!(r#"<meta http-equiv="Content-Security-Policy" content="{escaped}">"#)
}

fn html_unescape_attr(v: &str) -> String {
    if !v.contains('&') {
        return v.to_string();
    }
    v.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The policy an SSR page declares in its `<head>` meta tag, if any. Only the
/// head is read (up to the first `</head` or `<body`), which SSR writes
/// before any route content.
pub fn policy_from_meta(html: &str) -> Option<String> {
    let b = html.as_bytes();
    let mut pos = 0;
    while let Some(offset) = b[pos..].iter().position(|&c| c == b'<') {
        let open = pos + offset;
        if starts_with_ci(b, open, b"</head") && is_tag_name_end(b, open + b"</head".len()) {
            return None;
        }
        if starts_with_ci(b, open, b"<body") && is_tag_name_end(b, open + b"<body".len()) {
            return None;
        }
        if starts_with_ci(b, open, b"<meta") {
            let after = open + b"<meta".len();
            if is_tag_name_end(b, after) {
                let (attrs, next) = parse_attributes(html, after);
                pos = next.max(after);
                let is_csp = attrs.iter().any(|(n, v)| {
                    n == "http-equiv"
                        && v.as_deref().is_some_and(|v| {
                            v.trim().eq_ignore_ascii_case("content-security-policy")
                        })
                });
                if is_csp {
                    return attrs
                        .into_iter()
                        .find(|(n, _)| n == "content")
                        .and_then(|(_, v)| v)
                        .map(|v| html_unescape_attr(&v));
                }
                continue;
            }
        }
        pos = open + 1;
    }
    None
}

/// The header value for an HTML page: the policy SSR declared in the page, or
/// -- for HTML that did not come from SSR (hand-written static files, server
/// error pages) -- one hashed from the page's inline scripts. `report_uri` is
/// appended either way (a meta policy cannot carry one).
pub fn policy_for_page(html: &str, report_uri: Option<&str>) -> String {
    let base = policy_from_meta(html).unwrap_or_else(|| policy_for_html(html, None));
    match report_uri {
        Some(uri) => format!("{base}; report-uri {uri}"),
        None => base,
    }
}

const URL_ATTRIBUTES: &[&str] =
    &["href", "src", "action", "formaction", "xlink:href", "data", "srcdoc"];

fn is_javascript_url(value: &str) -> bool {
    // Browsers strip leading C0 controls/space and ASCII tab/newline anywhere
    // in the scheme before matching it.
    let cleaned: String = value
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .take(11)
        .collect();
    cleaned.to_ascii_lowercase().starts_with("javascript:")
}

/// Markup that no hash-based `script-src` can allow: inline event handler
/// attributes (`on*=`) and `javascript:` URLs. An Aether page must have none.
/// Returns human-readable descriptions of each offending site.
pub fn inline_code_violations(html: &str) -> Vec<String> {
    let b = html.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < b.len() {
        let Some(rel) = b[pos..].iter().position(|&c| c == b'<') else { break };
        let lt = pos + rel;
        if lt + 1 >= b.len() || !b[lt + 1].is_ascii_alphabetic() {
            if starts_with_ci(b, lt, b"<!--") {
                pos = find_ci(b, lt + 4, b"-->").map_or(b.len(), |e| e + 3);
            } else {
                pos = lt + 1;
            }
            continue;
        }
        let name_start = lt + 1;
        let mut name_end = name_start;
        while !is_tag_name_end(b, name_end) {
            name_end += 1;
        }
        let tag = html[name_start..name_end].to_ascii_lowercase();
        let (attrs, after) = parse_attributes(html, name_end);
        for (name, value) in &attrs {
            if name.starts_with("on") && name.len() > 2 {
                out.push(format!("<{tag} {name}=...> inline event handler"));
            }
            if let Some(v) = value {
                if URL_ATTRIBUTES.contains(&name.as_str()) && is_javascript_url(v) {
                    out.push(format!("<{tag} {name}=\"javascript:...\"> javascript: URL"));
                }
            }
        }
        pos = after.max(name_end);
        // Raw-text elements: their content is not markup.
        if matches!(tag.as_str(), "script" | "style" | "textarea" | "title" | "xmp") {
            let close = format!("</{tag}");
            pos = find_ci(b, pos, close.as_bytes()).unwrap_or(b.len());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_inline_executable_scripts() {
        let html = concat!(
            "<script id=\"__AE_STATE__\" type=\"application/json\">{\"a\":1}</script>",
            "<script type=\"module\" src=\"/x.js\"></script>",
            "<SCRIPT type=\"module\">import('/a.js')</SCRIPT>",
            "<script>var a = 1;</script>",
            "<script type='text/javascript; charset=utf-8'>b()</script>",
            "<scripts>not a script</scripts>",
            "<template><script type=application/ld+json>{}</script></template>",
        );
        let bodies: Vec<&str> = inline_scripts(html).iter().map(|s| s.body).collect();
        assert_eq!(bodies, vec!["import('/a.js')", "var a = 1;", "b()"]);
    }

    #[test]
    fn hash_matches_known_vector_and_is_deduplicated() {
        let html = "<script>hello world</script><p></p><script>hello world</script>";
        assert_eq!(
            script_hash_sources(html),
            vec!["'sha256-uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek='".to_string()]
        );
        // Cached path returns the same value.
        assert_eq!(
            script_hash_source("hello world"),
            "'sha256-uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek='"
        );
    }

    #[test]
    fn policy_shape() {
        let p = policy_for_html("<script>hello world</script>", None);
        assert_eq!(
            p,
            "script-src 'self' 'sha256-uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek='; \
             worker-src 'self' blob:; object-src 'none'; base-uri 'none'; \
             require-trusted-types-for 'script'; trusted-types aether"
        );
        assert!(!p.contains("unsafe"));
        assert!(!p.contains("strict-dynamic"));
        let with_report = policy_for_html("<p>no scripts</p>", Some(DEV_REPORT_PATH));
        assert!(with_report.starts_with("script-src 'self'; worker-src 'self' blob:; object-src"));
        assert!(with_report.ends_with("; report-uri /_aether/api/dev/csp-report"));

        let with_origin = policy_from_sources_with_self_origin(
            &[],
            &["'sha256-abc='".to_string()],
            None,
            Some("https://static.example.test"),
        );
        assert!(with_origin.contains("script-src 'self' https://static.example.test 'sha256-abc=';"));
        assert!(with_origin.contains("worker-src 'self' https://static.example.test blob:;"));
        assert!(!with_origin.contains("default-src"));
        assert!(!with_origin.contains("img-src"));
        assert!(!with_origin.contains("unsafe"));
    }

    #[test]
    fn import_map_origins_are_allowed() {
        let html = r#"<script type="importmap">{"imports":{"react":"https://esm.sh/react@19","a":"/local.js","b":"https://ESM.sh/x"},"scopes":{"/s/":{"c":"https://cdn.example.com:8443/c.js"}}}</script>"#;
        assert_eq!(
            import_map_origins(html),
            vec!["https://esm.sh", "https://cdn.example.com:8443"]
        );
        let p = policy_for_html(html, None);
        assert!(
            p.starts_with("script-src 'self' https://esm.sh https://cdn.example.com:8443 'sha256-"),
            "{p}"
        );
        assert_eq!(url_origin("https://user@evil.com/x"), None);
        assert_eq!(url_origin("javascript:alert(1)"), None);
        assert_eq!(url_origin("//esm.sh/x"), None);
    }

    #[test]
    fn meta_round_trip_and_page_policy() {
        let policy = policy_for_html("<script>hello world</script>", None);
        let page = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\">{}<script>hello world</script></head>\
             <body><main><meta http-equiv=\"Content-Security-Policy\" content=\"script-src *\"></main></body></html>",
            meta_tag(&policy)
        );
        assert_eq!(policy_from_meta(&page).as_deref(), Some(policy.as_str()));
        assert_eq!(
            policy_for_page(&page, Some(DEV_REPORT_PATH)),
            format!("{policy}; report-uri {DEV_REPORT_PATH}")
        );
        // A meta tag in the body (route content) is never read.
        let body_only = "<html><head></head><body><meta http-equiv=\"content-security-policy\" content=\"script-src *\"></body></html>";
        assert_eq!(policy_from_meta(body_only), None);
        // Non-SSR HTML falls back to hashing.
        assert_eq!(policy_for_page("<script>hello world</script>", None), policy);
    }

    #[test]
    fn finds_inline_handlers_and_javascript_urls() {
        let html = concat!(
            "<a href=\"/ok\" ae-on-click=\"1\">ok</a>",
            "<img src=x onerror=\"alert(1)\">",
            "<a href=' JaVa\tScript:alert(1)'>x</a>",
            "<script>if (a<b) { x.onclick = 1; }</script>",
            "<style>a[onclick]{}</style>",
            "<!-- <div onclick=\"x\"> -->",
            "<p>javascript: is fine in text</p>",
        );
        let v = inline_code_violations(html);
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(v[0].contains("onerror"));
        assert!(v[1].contains("javascript:"));
    }
}
