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

//! The one mapping between an app route and the URL its page lives at.
//!
//! The bundler writes each route's page as `<route>.html` (web) and
//! `<route>.pb` (native) under `dist/`, the root route as `index.*` and a
//! directory route (`/docs/`) as `docs/index.*`. A static host (a CDN, a shared web host)
//! serves those files as they are, under the app's `base_path`; `aether_server`
//! accepts the same URLs and renders the route instead (it strips the
//! extension and the base path). So every client asks for the explicit file:
//! one request, the same URL on a static host and behind the server.
//!
//! Callers: the bundler (literal links in the pages it writes), the native
//! client core (navigation, prefetch, lazy views, native asset fetches) and,
//! through a TypeScript port in `client/web/runtime/src/route_url.ts`, the web
//! runtime. `tools/testing/testdata/route_url_vectors.json` is the shared table
//! both implementations are tested against.
//!
//! Rules shared by every function here:
//! - Left exactly as given: an empty target, an in-page `#anchor`, a query-only target (`?tab=2`),
//!   a URL with a scheme (`https:`, `mailto:`, ...), a protocol-relative `//host` URL, and anything
//!   with a backslash or a control byte (callers that navigate reject those).
//! - A target without a leading `/` is app-root-relative (`studio` is `/studio`). Resolve
//!   page-relative links first ([`crate::route::resolve_canonical_url`]).
//! - `?query` and `#hash` are carried over unchanged.
//! - Idempotent: a URL this module produced resolves to itself, so a link the bundler already
//!   resolved is never prefixed twice at runtime. A target already under `base_path` is treated as
//!   resolved (the same rule as [`crate::route::apply_base_path`]).

use crate::route::{normalize_base_path, trim_route_whitespace, url_has_scheme, ROUTE_EXTENSIONS};

/// Which page of a route a client fetches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteFormat {
    /// The web page, `<route>.html`.
    Html,
    /// The native `LayoutResponse`, `<route>.pb`.
    Pb,
}

impl RouteFormat {
    /// The file extension of this format, with its dot.
    pub fn extension(self) -> &'static str {
        match self {
            RouteFormat::Html => ".html",
            RouteFormat::Pb => ".pb",
        }
    }

    /// `"html"` / `"pb"`; anything else is `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        match trim_route_whitespace(raw).to_ascii_lowercase().as_str() {
            "html" => Some(RouteFormat::Html),
            "pb" => Some(RouteFormat::Pb),
            _ => None,
        }
    }
}

/// How a web client shows a route in the address bar (`sys.url_style`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UrlStyle {
    /// Extensionless (`/studio`): a server, or a host that rewrites to `.html`.
    #[default]
    Clean,
    /// The page's file (`/studio.html`): a plain static host, where only the
    /// file URL survives a reload or a shared link.
    Html,
}

impl UrlStyle {
    /// `"html"` is [`UrlStyle::Html`]; anything else (including `""`) is
    /// [`UrlStyle::Clean`].
    pub fn parse(raw: &str) -> Self {
        if trim_route_whitespace(raw).eq_ignore_ascii_case("html") {
            UrlStyle::Html
        } else {
            UrlStyle::Clean
        }
    }

    /// `"clean"` / `"html"`, the value stamped as `sys.url_style`.
    pub fn as_str(self) -> &'static str {
        match self {
            UrlStyle::Clean => "clean",
            UrlStyle::Html => "html",
        }
    }
}

/// Whether `target` (already trimmed) is left exactly as given (see the
/// module docs).
fn is_passthrough(target: &str) -> bool {
    target.is_empty()
        || target.starts_with('#')
        || target.starts_with('?')
        || target.starts_with("//")
        || url_has_scheme(target)
        || target.chars().any(|c| c == '\\' || (c as u32) < 0x20 || c == '\x7f')
}

/// `target` split at its first `?` or `#`: the path and the suffix (which
/// starts with that character, or is empty).
fn split_suffix(target: &str) -> (&str, &str) {
    match target.find(['?', '#']) {
        Some(i) => target.split_at(i),
        None => (target, ""),
    }
}

/// `path` with a leading `/`.
fn rooted(path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// The part of the rooted `path` after `base` (normalized), when `path` is
/// `base` itself or under it: `""` or a rest starting with `/`.
fn strip_base<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    if base.is_empty() {
        return None;
    }
    path.strip_prefix(base).filter(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `path` without one trailing route extension (`.html`, `.pb`, `.tsx`, ...).
fn strip_route_extension(path: &str) -> &str {
    for ext in ROUTE_EXTENSIONS {
        if let Some(stripped) = path.strip_suffix(ext) {
            if !stripped.is_empty() && !stripped.ends_with('/') {
                return stripped;
            }
        }
    }
    path
}

/// The rooted `path` with `.` / `..` segments collapsed (never above the
/// root) and repeated slashes removed. A trailing slash is kept. Percent-
/// encoded dots (`%2e`) count as dots, as a browser's URL parser treats them,
/// so `%2e%2e` can't climb out of the base path either.
fn collapse_segments(path: &str) -> String {
    let trailing_slash = path.len() > 1 && path.ends_with('/');
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        let dots = if seg.len() <= 6 {
            seg.to_ascii_lowercase().replace("%2e", ".")
        } else {
            String::new()
        };
        match (seg, dots.as_str()) {
            ("", _) | (_, ".") => {}
            (_, "..") => {
                out.pop();
            }
            (s, _) => out.push(s),
        }
    }
    let mut joined = format!("/{}", out.join("/"));
    if trailing_slash && joined != "/" {
        joined.push('/');
    }
    joined
}

/// The app-root-relative route of the rooted `path` (base path removed):
/// dot segments collapsed and one route extension removed. `"/"` for the root.
fn app_route_path(path: &str, base: &str) -> String {
    let inner = match strip_base(path, base) {
        Some("") => "/",
        Some(rest) => rest,
        None => path,
    };
    let collapsed = collapse_segments(inner);
    if collapsed.ends_with('/') {
        return collapsed;
    }
    strip_route_extension(&collapsed).to_string()
}

/// The file a route's page is written to under `dist/`, without its
/// extension: `index` for the root, `docs/index` for a directory route
/// (`/docs/`), else the route without its leading slash.
pub fn route_file_stem(route: &str) -> String {
    let path = app_route_path(&rooted(trim_route_whitespace(split_suffix(route).0)), "");
    if path == "/" {
        "index".to_string()
    } else if let Some(dir) = path.strip_suffix('/') {
        format!("{}/index", dir.trim_start_matches('/'))
    } else {
        path.trim_start_matches('/').to_string()
    }
}

/// The URL of `route`'s page in `format` under `base_path`:
/// `('/studio', '/site', Pb)` is `/site/studio.pb`, `('/', '/site', Html)` is
/// `/site/index.html`, `('/docs/', '', Pb)` is `/docs/index.pb`.
pub fn route_url(route: &str, base_path: &str, format: RouteFormat) -> String {
    let target = trim_route_whitespace(route);
    if is_passthrough(target) {
        return route.to_string();
    }
    let base = normalize_base_path(base_path);
    let (path, suffix) = split_suffix(target);
    let app_path = app_route_path(&rooted(path), &base);
    let stem = route_file_stem(&app_path);
    format!("{base}/{stem}{}{suffix}", format.extension())
}

/// What the address bar shows for `route` under `base_path` in `style`:
/// [`UrlStyle::Clean`] is the extensionless route under the base path
/// (`/site/studio`, `/site/` for the root), [`UrlStyle::Html`] is its page
/// ([`route_url`] with [`RouteFormat::Html`]).
pub fn display_url(route: &str, base_path: &str, style: UrlStyle) -> String {
    let target = trim_route_whitespace(route);
    if is_passthrough(target) {
        return route.to_string();
    }
    if style == UrlStyle::Html {
        return route_url(route, base_path, RouteFormat::Html);
    }
    let base = normalize_base_path(base_path);
    let (path, suffix) = split_suffix(target);
    let app_path = app_route_path(&rooted(path), &base);
    if base.is_empty() {
        format!("{app_path}{suffix}")
    } else {
        format!("{base}{app_path}{suffix}")
    }
}

/// The canonical route a page URL path names: the inverse of [`route_url`]
/// and [`display_url`]. `('/site/studio.html', '/site')` and
/// `('/site/studio', '/site')` are `/studio`; `('/site/index.html', '/site')`
/// is `/index` and `('/site/', '/site')` is `/`. A path outside `base_path`
/// keeps its whole path. Query and hash are dropped. Passthrough input (see
/// the module docs) is returned as given.
pub fn url_route(url_path: &str, base_path: &str) -> String {
    let target = trim_route_whitespace(url_path);
    if is_passthrough(target) {
        return url_path.to_string();
    }
    let base = normalize_base_path(base_path);
    let path = app_route_path(&rooted(split_suffix(target).0), &base);
    if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path
    }
}

/// The URL of an app asset under `base_path`: `('_aether/styles/x.pb',
/// '/site')` and `('/images/a.svg', '/site')` are `/site/_aether/styles/x.pb`
/// and `/site/images/a.svg`. Asset paths are app-root-relative, like routes.
/// The extension is never touched.
pub fn asset_url(path: &str, base_path: &str) -> String {
    let target = trim_route_whitespace(path);
    if is_passthrough(target) {
        return path.to_string();
    }
    let base = normalize_base_path(base_path);
    let (p, suffix) = split_suffix(target);
    let collapsed = collapse_segments(&rooted(p));
    match strip_base(&collapsed, &base) {
        Some(_) => format!("{collapsed}{suffix}"),
        None => format!("{base}{collapsed}{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const VECTORS: &str = include_str!("../../tools/testing/testdata/route_url_vectors.json");

    fn s<'a>(case: &'a Value, key: &str) -> &'a str {
        case[key].as_str().unwrap_or_else(|| panic!("missing {key} in {case}"))
    }

    fn table<'a>(doc: &'a Value, key: &str) -> &'a Vec<Value> {
        doc[key].as_array().unwrap_or_else(|| panic!("missing table {key}"))
    }

    #[test]
    fn shared_vectors() {
        let doc: Value = serde_json::from_str(VECTORS).expect("vectors parse");
        let mut total = 0;
        for case in table(&doc, "route_url") {
            let format = RouteFormat::parse(s(case, "format")).expect("format");
            let got = route_url(s(case, "route"), s(case, "base_path"), format);
            assert_eq!(got, s(case, "expected"), "route_url {case}");
            // Idempotent: a produced URL resolves to itself.
            assert_eq!(route_url(&got, s(case, "base_path"), format), got, "idempotent {case}");
            total += 1;
        }
        for case in table(&doc, "display_url") {
            let style = UrlStyle::parse(s(case, "url_style"));
            let got = display_url(s(case, "route"), s(case, "base_path"), style);
            assert_eq!(got, s(case, "expected"), "display_url {case}");
            assert_eq!(display_url(&got, s(case, "base_path"), style), got, "idempotent {case}");
            total += 1;
        }
        for case in table(&doc, "url_route") {
            let got = url_route(s(case, "url"), s(case, "base_path"));
            assert_eq!(got, s(case, "expected"), "url_route {case}");
            total += 1;
        }
        for case in table(&doc, "asset_url") {
            let got = asset_url(s(case, "path"), s(case, "base_path"));
            assert_eq!(got, s(case, "expected"), "asset_url {case}");
            assert_eq!(asset_url(&got, s(case, "base_path")), got, "idempotent {case}");
            total += 1;
        }
        for case in table(&doc, "route_file_stem") {
            assert_eq!(route_file_stem(s(case, "route")), s(case, "expected"), "stem {case}");
            total += 1;
        }
        assert!(total >= 60, "vector file looks truncated ({total} cases)");
    }

    #[test]
    fn round_trips_through_url_route() {
        for base in ["", "/site", "/static/apps/demo"] {
            for route in ["/studio", "/jsx/09_todomvc", "/es/docs/intro", "/index"] {
                for format in [RouteFormat::Html, RouteFormat::Pb] {
                    assert_eq!(url_route(&route_url(route, base, format), base), route);
                }
                for style in [UrlStyle::Clean, UrlStyle::Html] {
                    assert_eq!(url_route(&display_url(route, base, style), base), route);
                }
            }
        }
    }

    #[test]
    fn parses_format_and_style() {
        assert_eq!(RouteFormat::parse(" PB "), Some(RouteFormat::Pb));
        assert_eq!(RouteFormat::parse("json"), None);
        assert_eq!(UrlStyle::parse("HTML"), UrlStyle::Html);
        assert_eq!(UrlStyle::parse(""), UrlStyle::Clean);
        assert_eq!(UrlStyle::parse("bogus"), UrlStyle::Clean);
        assert_eq!(UrlStyle::Html.as_str(), "html");
    }
}
