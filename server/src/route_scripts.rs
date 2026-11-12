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

//! Route scripts: `/_aether/scripts/routes/<route>.<hash>[.sandbox].js`.
//!
//! A route's code ships as a content-addressed script (see
//! `aether_web_ssr::RouteScripts`). A page names the script by hash, so
//! the script must be servable as long as the page that named it may still
//! be loading. The layout handler registers each route's scripts here when it
//! finalizes the route's artifacts. The request path then serves them from
//! memory, falls back to the build's `dist/` copy (indexed at boot by
//! `static_cache`), and otherwise answers 404. It never touches the disk
//! directly and never falls through to the HTML fallback.
//!
//! The registry keeps the last [`HASHES_KEPT_PER_SCRIPT`] versions of each
//! route's page and sandbox script: enough for a page rendered just before an
//! edit to finish loading, without growing on every dev-mode edit.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, RwLock};

use aether_web_ssr::RouteScripts;
use axum::http::header::{
    HeaderValue, ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};

/// How many versions of one route script stay servable.
const HASHES_KEPT_PER_SCRIPT: usize = 4;

const SANDBOX_SUFFIX: &str = ".sandbox.js";

#[derive(Default)]
struct Registry {
    /// Script text by path relative to the route scripts prefix.
    files: HashMap<String, Arc<str>>,
    /// Registered paths per script (`<stem>` or `<stem>.sandbox`), oldest
    /// first.
    versions: HashMap<String, VecDeque<String>>,
}

impl Registry {
    fn insert(&mut self, script_key: String, rel_path: String, text: &str) {
        if self.files.contains_key(&rel_path) {
            return;
        }
        self.files.insert(rel_path.clone(), Arc::from(text));
        let versions = self.versions.entry(script_key).or_default();
        versions.push_back(rel_path);
        while versions.len() > HASHES_KEPT_PER_SCRIPT {
            if let Some(old) = versions.pop_front() {
                self.files.remove(&old);
            }
        }
    }
}

static REGISTRY: LazyLock<RwLock<Registry>> = LazyLock::new(|| RwLock::new(Registry::default()));

/// The scripts `scripts` would be served at for `route`, as
/// `(script key, relative path, text)`.
fn entries<'a>(route: &str, scripts: &'a RouteScripts) -> Vec<(String, String, &'a str)> {
    let mut out = Vec::with_capacity(2);
    let Some(stem) = aether_web_ssr::route_script_stem(route) else {
        return out;
    };
    if let Some(path) = scripts.page_path(route) {
        out.push((stem.clone(), path, scripts.page_js.as_str()));
    }
    if let (Some(path), Some(js)) = (scripts.sandbox_path(route), scripts.sandbox_js.as_deref()) {
        out.push((format!("{stem}.sandbox"), path, js));
    }
    out
}

/// Makes `route`'s scripts servable. Cheap when they already are (a read
/// lock and a lookup), so it is safe on every layout request.
pub fn register(route: &str, scripts: &RouteScripts) {
    let entries = entries(route, scripts);
    if entries.is_empty() {
        return;
    }
    if let Ok(reg) = REGISTRY.read() {
        if entries.iter().all(|(_, path, _)| reg.files.contains_key(path)) {
            return;
        }
    }
    if let Ok(mut reg) = REGISTRY.write() {
        for (key, path, text) in entries {
            reg.insert(key, path, text);
        }
    }
}

/// The registered text of the script at `rel_path`, if any.
fn lookup(rel_path: &str) -> Option<Arc<str>> {
    REGISTRY.read().ok()?.files.get(rel_path).cloned()
}

/// A script path's content hash: `<stem>.<hash>.js` or
/// `<stem>.<hash>.sandbox.js`, where the hash is 8 lowercase hex digits and
/// the stem has no `..` or empty segment. `None` for anything else, which is
/// then never looked up.
fn parse_script_path(rel_path: &str) -> Option<(&str, bool)> {
    let (rest, is_sandbox) = match rel_path.strip_suffix(SANDBOX_SUFFIX) {
        Some(rest) => (rest, true),
        None => (rel_path.strip_suffix(".js")?, false),
    };
    let (stem, hash) = rest.rsplit_once('.')?;
    let hash_ok = hash.len() == 8 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let stem_ok = aether_web_ssr::route_script_stem(stem).as_deref() == Some(stem);
    (hash_ok && stem_ok).then_some((hash, is_sandbox))
}

/// Serves `rel_path` (the part of the request path after the route scripts
/// prefix): from the registry, else from `dist_file`'s boot-indexed copy,
/// else 404.
pub fn serve(
    rel_path: &str,
    request_headers: &HeaderMap,
    dist_file: impl FnOnce() -> Option<Arc<Vec<u8>>>,
) -> Response {
    let Some((hash, is_sandbox)) = parse_script_path(rel_path) else {
        return not_found();
    };
    let body: Vec<u8> = if let Some(text) = lookup(rel_path) {
        text.as_bytes().to_vec()
    } else if let Some(bytes) = dist_file() {
        bytes.as_ref().clone()
    } else {
        return not_found();
    };

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    let etag = format!("\"{hash}\"");
    if let Ok(v) = HeaderValue::from_str(&etag) {
        headers.insert(ETAG, v);
    }
    if is_sandbox {
        // The sandbox frame has an opaque origin, so its module load is
        // cross-origin.
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    }
    let revalidated = request_headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().trim_start_matches("W/").trim_matches('"') == hash);
    if revalidated {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }
    (StatusCode::OK, headers, body).into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"))],
        "Not Found",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts(page: &str, sandbox: Option<&str>) -> RouteScripts {
        let hash = |s: &str| {
            let h = s.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193));
            format!("{h:08x}")
        };
        RouteScripts {
            page_js: page.to_string(),
            page_hash: hash(page),
            sandbox_js: sandbox.map(str::to_string),
            sandbox_hash: sandbox.map(hash),
        }
    }

    async fn body_of(resp: Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[test]
    fn script_paths_are_parsed_strictly() {
        assert_eq!(parse_script_path("index.0123abcd.js"), Some(("0123abcd", false)));
        assert_eq!(parse_script_path("jsx/09_todomvc.0123abcd.sandbox.js"), Some(("0123abcd", true)));
        for bad in [
            "index.js",
            "index.0123ABCD.js",
            "index.0123abc.js",
            "../index.0123abcd.js",
            "a//b.0123abcd.js",
            "/index.0123abcd.js",
            "index.0123abcd.json",
            ".0123abcd.js",
        ] {
            assert_eq!(parse_script_path(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn registered_scripts_are_served_immutably() {
        let s = scripts("/*page u6c-served*/", Some("/*sandbox u6c-served*/"));
        register("/u6c/served", &s);
        let page = s.page_path("/u6c/served").unwrap();
        let sandbox = s.sandbox_path("/u6c/served").unwrap();

        let resp = serve(&page, &HeaderMap::new(), || None);
        assert_eq!(resp.status(), StatusCode::OK);
        let h = resp.headers().clone();
        assert_eq!(h[CONTENT_TYPE], "text/javascript; charset=utf-8");
        assert_eq!(h[CACHE_CONTROL], "public, max-age=31536000, immutable");
        assert_eq!(h[X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(h[ETAG], format!("\"{}\"", s.page_hash).as_str());
        assert!(h.get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
        assert_eq!(body_of(resp).await, s.page_js);

        let resp = serve(&sandbox, &HeaderMap::new(), || None);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        assert_eq!(body_of(resp).await, "/*sandbox u6c-served*/");

        let mut inm = HeaderMap::new();
        inm.insert(IF_NONE_MATCH, HeaderValue::from_str(&format!("W/\"{}\"", s.page_hash)).unwrap());
        assert_eq!(serve(&page, &inm, || None).status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn unknown_scripts_fall_back_to_dist_then_404() {
        let path = "u6c/unknown.0123abcd.js";
        assert_eq!(serve(path, &HeaderMap::new(), || None).status(), StatusCode::NOT_FOUND);
        let resp = serve(path, &HeaderMap::new(), || Some(Arc::new(b"/*dist*/".to_vec())));
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_of(resp).await, "/*dist*/");
        // A malformed path is never looked up anywhere.
        let resp = serve("u6c/unknown.json", &HeaderMap::new(), || panic!("looked up"));
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn only_recent_versions_stay_servable() {
        let route = "/u6c/versions";
        let all: Vec<RouteScripts> =
            (0..HASHES_KEPT_PER_SCRIPT + 2).map(|i| scripts(&format!("/*v{i}*/"), None)).collect();
        for s in &all {
            register(route, s);
        }
        let (evicted, kept) = all.split_at(2);
        for s in evicted {
            assert!(lookup(&s.page_path(route).unwrap()).is_none());
        }
        for s in kept {
            assert!(lookup(&s.page_path(route).unwrap()).is_some());
        }
        // Re-registering a kept version does not reorder or evict.
        register(route, &kept[0]);
        assert!(lookup(&kept[0].page_path(route).unwrap()).is_some());
    }

    #[test]
    fn routes_without_code_or_a_safe_name_register_nothing() {
        register("/u6c/empty", &RouteScripts::default());
        let s = scripts("/*unsafe*/", None);
        register("/u6c/../evil", &s);
        assert!(lookup(&format!("u6c/../evil.{}.js", s.page_hash)).is_none());
    }
}
