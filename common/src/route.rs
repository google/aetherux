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

//! Pure, zero-dependency canonical route normalization, compile-time URL/asset
//! canonicalization, route trust key resolution, and RPC allowlist matching.

use serde_json::Value;
use std::path::Path;

/// Recognized source, binary, and template extensions to strip from canonical routes.
pub const ROUTE_EXTENSIONS: &[&str] =
    &[".tsx", ".jsx", ".kt", ".kts", ".dart", ".html", ".htm", ".md", ".json", ".pb"];

/// Recognized static asset extensions that MUST preserve their extension in canonical URLs.
pub const STATIC_ASSET_EXTENSIONS: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".svg", ".ico", ".css", ".js", ".mjs",
    ".wasm", ".woff", ".woff2", ".ttf", ".otf", ".mp4", ".webm", ".mp3", ".wav", ".pdf", ".zip",
    ".html", ".htm",
];

/// Collapses relative POSIX dot-segments (`.` and `..`) within a path string.
pub fn normalize_path_segments(path: &str) -> String {
    if path.starts_with('/')
        && !path.contains("//")
        && !path.contains("/./")
        && !path.contains("/../")
        && !path.ends_with("/.")
        && !path.ends_with("/..")
        && path != "/."
        && path != "/.."
    {
        return path.to_string();
    }
    let is_absolute = path.starts_with('/');
    let segments = path.split('/').filter(|s| !s.is_empty());
    let mut resolved: Vec<&str> = Vec::new();

    for seg in segments {
        if seg == "." {
            continue;
        } else if seg == ".." {
            resolved.pop();
        } else {
            resolved.push(seg);
        }
    }

    let joined = resolved.join("/");
    if is_absolute || !joined.is_empty() {
        format!("/{}", joined)
    } else {
        "/".to_string()
    }
}

#[inline]
fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// 1. Canonical Route Normalization
/// Transforms any route string, file path, or URL path into a canonical, extensionless Aether
/// route.
///
/// Invariants:
/// - Leading slash guaranteed (`/settings`, `/`)
/// - Strips query strings (`?foo=bar`) and anchor hashes (`#section`)
/// - Strips source, binary, and template extensions (`.tsx`, `.kt`, `.html`, `.md`, `.json`, `.pb`,
///   etc.)
/// - Collapses POSIX relative dot segments (`/a/b/../c` -> `/a/c`)
/// - Normalizes root/empty paths to `/`
pub fn normalize_canonical_route(route: &str) -> String {
    let mut clean = route.trim();
    if clean.is_empty() {
        return "/".to_string();
    }

    // 1. Strip query string and fragment identifier
    if let Some(pos) = clean.find('?') {
        clean = &clean[..pos];
    }
    if let Some(pos) = clean.find('#') {
        clean = &clean[..pos];
    }

    // 2. Strip leading ./
    if let Some(stripped) = clean.strip_prefix("./") {
        clean = stripped;
    }

    // 3. Iteratively strip known extensions on `&str` slice without allocating
    let mut changed = true;
    while changed {
        changed = false;
        for ext in ROUTE_EXTENSIONS {
            if let Some(stripped) = clean.strip_suffix(ext) {
                clean = stripped;
                changed = true;
            }
        }
    }

    // 4. Collapse POSIX dot segments
    let normalized = normalize_path_segments(clean);
    if normalized.is_empty() {
        "/".to_string()
    } else {
        normalized
    }
}

/// 2. Compile-Time URL & Link Canonicalization (Used by Transcoders)
/// Resolves a relative or absolute URL found in source markup against the screen's canonical base
/// folder.
///
/// - Preserves external protocols (`http://`, `https://`, `mailto:`, `tel:`, `javascript:`, `//`)
/// - Preserves in-page anchor-only links (`#section`)
/// - Separates path, query (`?a=1`), and hash (`#top`)
/// - Static assets (`.png`, `.css`): preserves extension and resolves path
/// - Document links: resolves path and canonicalizes to extensionless route
pub fn resolve_canonical_url(url: &str, current_route: &str) -> String {
    let trimmed = url.trim();

    // 0. Sanitize dangerous schemes without heap-allocating a lowercase copy
    if starts_with_ignore_ascii_case(trimmed, "javascript:")
        || starts_with_ignore_ascii_case(trimmed, "data:")
        || starts_with_ignore_ascii_case(trimmed, "vbscript:")
    {
        return "#".to_string();
    }

    // 1. External protocols, mailto, tel, protocol-relative (//)
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
        || trimmed.starts_with("tel:")
        || trimmed.starts_with("//")
    {
        return trimmed.to_string();
    }

    // 2. In-page anchor link
    if trimmed.starts_with('#') {
        return trimmed.to_string();
    }

    // 3. Separate path from ?query and #hash
    let (path_part, suffix_part) = if let Some(q_pos) = trimmed.find('?') {
        let (p, rest) = trimmed.split_at(q_pos);
        (p, rest)
    } else if let Some(h_pos) = trimmed.find('#') {
        let (p, rest) = trimmed.split_at(h_pos);
        (p, rest)
    } else {
        (trimmed, "")
    };

    if path_part.is_empty() {
        return format!("/{}", suffix_part);
    }

    // Determine if this target is a static asset (image, css, js, font, etc.)
    let is_static_asset = STATIC_ASSET_EXTENSIONS.iter().any(|ext| path_part.ends_with(ext));

    // 4. Resolve absolute vs relative path
    let resolved_path = if path_part.starts_with('/') {
        if is_static_asset {
            normalize_path_segments(path_part)
        } else {
            normalize_canonical_route(path_part)
        }
    } else {
        let clean_current = normalize_canonical_route(current_route);
        let base_folder = if current_route.ends_with('/')
            || clean_current.ends_with("/index")
            || clean_current.ends_with("/README")
        {
            let stem = clean_current.trim_end_matches("/index").trim_end_matches("/README");
            if stem.is_empty() {
                ""
            } else {
                stem
            }
        } else {
            match clean_current.rfind('/') {
                Some(idx) if idx > 0 => &clean_current[..idx],
                _ => "",
            }
        };

        // Relative path: prefix with current route's base folder
        let combined = if base_folder.is_empty() || base_folder == "/" {
            format!("/{}", path_part)
        } else {
            format!("{}/{}", base_folder.trim_end_matches('/'), path_part)
        };

        if is_static_asset {
            normalize_path_segments(&combined)
        } else {
            normalize_canonical_route(&combined)
        }
    };

    if suffix_part.is_empty() {
        resolved_path
    } else {
        format!("{}{}", resolved_path, suffix_part)
    }
}

/// 3. Mount Route Resolution (Used by Markdown Transcoder, Server, Bundler)
/// Translates a source file path or sub-route against `markdown_mounts` in
/// `aether_app_config.json`. Handles `index.md`, `README.md`, and nested slug mounting.
pub fn resolve_mount_route(file_or_route: &str, markdown_mounts: &[Value]) -> String {
    let clean = file_or_route
        .trim_start_matches('/')
        .trim_end_matches(".md")
        .trim_end_matches(".html")
        .trim_end_matches(".json");

    for mount in markdown_mounts {
        let m_route =
            mount.get("route").and_then(|r| r.as_str()).unwrap_or("/docs").trim_end_matches('/');
        let m_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs").trim_matches('/');
        let clean_m_route = m_route.trim_start_matches('/');

        if clean == clean_m_route
            || clean == format!("{}/index", clean_m_route)
            || clean == format!("{}/README", clean_m_route)
        {
            return m_route.to_string();
        } else if clean.starts_with(&format!("{}/", clean_m_route)) {
            return format!("/{}", clean);
        } else if clean == m_dir
            || clean == format!("{}/index", m_dir)
            || clean == format!("{}/README", m_dir)
        {
            return m_route.to_string();
        } else if let Some(sub) = clean.strip_prefix(&format!("{}/", m_dir)) {
            let stem = sub.trim_matches('/');
            if stem.is_empty() || stem == "index" || stem == "README" {
                return m_route.to_string();
            } else {
                return format!("{}/{}", m_route, stem);
            }
        } else if !clean.contains('/') && !clean.is_empty() {
            // Check if relative slug/file belongs to this mount's navigation or directory
            let in_nav = mount
                .get("navigation")
                .and_then(|n| n.as_array())
                .map(|cats| {
                    cats.iter().any(|cat| {
                        cat.get("items")
                            .and_then(|items| items.as_array())
                            .map(|items| {
                                items.iter().any(|it| {
                                    if let Some(s) = it.as_str() {
                                        s.trim_end_matches(".md").trim_end_matches(".html") == clean
                                    } else if let Some(obj) = it.as_object() {
                                        obj.get("file")
                                            .or_else(|| obj.get("path"))
                                            .or_else(|| obj.get("slug"))
                                            .and_then(|v| v.as_str())
                                            .map(|v| {
                                                v.trim_end_matches(".md").trim_end_matches(".html")
                                                    == clean
                                            })
                                            .unwrap_or(false)
                                    } else {
                                        false
                                    }
                                })
                            })
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);

            if in_nav {
                if clean == "index" || clean == "README" {
                    return m_route.to_string();
                } else {
                    return format!("{}/{}", m_route, clean);
                }
            }
        }
    }

    normalize_canonical_route(file_or_route)
}

/// 4. Disk File Path to Canonical Route Converter
/// Derives the canonical route stem from a physical file path relative to src_root.
pub fn derive_route_from_path(file_path: &Path, src_root: &Path) -> String {
    let rel_path = file_path.strip_prefix(src_root).unwrap_or(file_path);
    let path_str = rel_path.to_string_lossy().replace('\\', "/");
    normalize_canonical_route(&path_str)
}

/// 5. Route Trust Matching
///
/// Trust is per route and comes from `sandbox.trusted_routes` in
/// `aether_app_config.json`. A route is matched on its *trust key*: the path
/// with query, fragment, dot segments, percent-escapes and source extension
/// removed, so `/jsx/x`, `jsx/x.tsx`, `/%6Asx/x?y=1` and `/admin/../jsx/x`
/// are one route. Anything that cannot name a route -- an empty segment
/// (`//host/x`, `/a//b`), a `..` above the root, a bad escape, a second layer
/// of encoding (`%252e`), a decoded `/` `?` `#`, a backslash or a control
/// byte -- has no key and is never trusted, whatever the patterns say.
pub fn is_route_trusted(route: &str, trusted_routes: &[String]) -> bool {
    match route_trust_key(route) {
        Some(key) => trusted_routes.iter().any(|pattern| route_pattern_matches(&key, pattern)),
        None => false,
    }
}

/// Returns `true` when `route` names the built-in Aether Studio workbench
/// (`/_aether/studio`, `/_aether/studio/*`). An app's own `/studio` route is an
/// ordinary route.
pub fn is_studio_framework_route(route: &str) -> bool {
    let Some(key) = route_trust_key(route) else {
        return false;
    };
    key == "_aether/studio" || key.starts_with("_aether/studio/")
}

/// Appends implicit wildcard trust patterns (`<dir>/*` and `<route>/*`) for
/// every entry in `markdown_mounts`. Because the Markdown compiler never emits
/// user scripts (`Action.script`, `html_source`, or route JS modules), mounted
/// Markdown documentation trees are trusted automatically without requiring
/// manual entries in `sandbox.trusted_routes`.
pub fn extend_trusted_routes_with_markdown_mounts(
    trusted_routes: &mut Vec<String>,
    markdown_mounts: &[Value],
    base_path: &str,
) {
    let bp_clean = trim_route_whitespace(base_path).trim_matches('/');
    let push_unique = |list: &mut Vec<String>, pattern: String| {
        if !list.contains(&pattern) {
            list.push(pattern);
        }
    };

    for mount in markdown_mounts {
        let m_route = mount.get("route").and_then(|r| r.as_str()).unwrap_or("/docs");
        let m_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs");
        for raw_prefix in [m_route, m_dir] {
            let Some(prefix_key) = route_trust_key(raw_prefix) else {
                continue;
            };
            if prefix_key == "index" {
                continue;
            }
            let base_key = if !bp_clean.is_empty() {
                prefix_key
                    .strip_prefix(bp_clean)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .unwrap_or(prefix_key.as_str())
                    .to_string()
            } else {
                prefix_key.clone()
            };
            if !base_key.is_empty() && base_key != "index" {
                push_unique(trusted_routes, format!("{base_key}/*"));
                if !bp_clean.is_empty() {
                    push_unique(trusted_routes, format!("{bp_clean}/{base_key}/*"));
                }
            }
        }
    }
}

/// Returns `true` when `route` resolves to a valid trust key inside any
/// configured `markdown_mounts` subtree (matching either `route` or `dir`, with
/// or without `base_path`). Fails closed (`false`) if `route` has no valid
/// [`route_trust_key`].
pub fn is_markdown_mount_route(route: &str, markdown_mounts: &[Value], base_path: &str) -> bool {
    if markdown_mounts.is_empty() || route_trust_key(route).is_none() {
        return false;
    }
    let mut mount_patterns = Vec::with_capacity(markdown_mounts.len() * 4);
    extend_trusted_routes_with_markdown_mounts(&mut mount_patterns, markdown_mounts, base_path);
    is_route_trusted(route, &mount_patterns)
}

/// The app's `base_path` from `aether_app_config.json` in canonical form: a
/// leading `/`, no trailing `/`, and empty for an app mounted at the root
/// (`""`, `"/"` or whitespace).
pub fn normalize_base_path(raw: &str) -> String {
    let trimmed = trim_route_whitespace(raw).trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

/// `route` as the app's server mounts it under `base_path` (see
/// [`normalize_base_path`]): `/jsx/x` under `/_aether` is `/_aether/jsx/x`.
/// A relative route gains a leading `/`. Left as it is: an empty route or
/// base path, an in-page `#anchor`, a URL with a scheme or a
/// protocol-relative `//host` URL, and a route already under the base path.
/// The same rules as the web runtime's `resolveBasePathTarget`.
pub fn apply_base_path(route: &str, base_path: &str) -> String {
    let base = normalize_base_path(base_path);
    let trimmed = trim_route_whitespace(route);
    if base.is_empty() || trimmed.is_empty() || trimmed.starts_with('#') {
        return route.to_string();
    }
    if trimmed.starts_with("//") || url_has_scheme(trimmed) {
        return route.to_string();
    }
    let rooted = if trimmed.starts_with('/') { trimmed.to_string() } else { format!("/{trimmed}") };
    let under_base = rooted
        .strip_prefix(base.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']));
    if under_base {
        rooted
    } else {
        format!("{base}{rooted}")
    }
}

/// Whether `s` starts with an RFC 3986 scheme (`ALPHA *( ALPHA / DIGIT / "+" /
/// "-" / "." ) ":"`) before any `/`, `?` or `#`.
pub(crate) fn url_has_scheme(s: &str) -> bool {
    let Some(colon) = s.find(':') else { return false };
    let scheme = &s[..colon];
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The canonical key a route is trusted under, or `None` when the input
/// cannot name a route (see [`is_route_trusted`]). The key has no leading
/// slash; the root is `index`.
pub fn route_trust_key(route: &str) -> Option<String> {
    let trimmed = trim_route_whitespace(route);
    if trimmed.chars().any(|c| is_route_control(c) || c == '\\') {
        return None;
    }
    let end = trimmed.find(|c| c == '?' || c == '#').unwrap_or(trimmed.len());
    let mut body = &trimmed[..end];
    body = body.strip_prefix('/').unwrap_or(body);
    body = body.strip_suffix('/').unwrap_or(body);

    let mut segments: Vec<String> = Vec::new();
    if !body.is_empty() {
        for raw in body.split('/') {
            if raw.is_empty() {
                return None;
            }
            let seg = percent_decode_strict(raw)?;
            if seg.chars().any(|c| is_route_control(c) || matches!(c, '/' | '\\' | '%' | '?' | '#'))
            {
                return None;
            }
            match seg.as_str() {
                "." => {}
                ".." => {
                    segments.pop()?;
                }
                _ => segments.push(seg),
            }
        }
    }
    if let Some(last) = segments.last_mut() {
        let keep = strip_route_extensions(last).len();
        if keep == 0 {
            return None;
        }
        last.truncate(keep);
    }
    if segments.is_empty() {
        return Some("index".to_string());
    }
    Some(segments.join("/"))
}

/// Whether the trust key `key` (from [`route_trust_key`]) is covered by one
/// configured `pattern`. See [`is_route_trusted`] for the pattern forms.
pub fn route_pattern_matches(key: &str, pattern: &str) -> bool {
    let pattern = trim_route_whitespace(pattern);
    if pattern.is_empty() {
        return false;
    }
    if pattern == "*" || pattern == "/*" {
        return true;
    }
    let (stem, wildcard) = match pattern.strip_suffix('*') {
        Some(stem) => (stem, true),
        None => (pattern, false),
    };
    let Some(pattern_key) = route_trust_key(stem) else {
        return false;
    };
    key == pattern_key
        || (wildcard
            && key.strip_prefix(pattern_key.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

pub(crate) fn trim_route_whitespace(s: &str) -> &str {
    s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'))
}

#[inline]
fn is_route_control(c: char) -> bool {
    (c as u32) < 0x20 || c == '\x7f'
}

fn percent_decode_strict(segment: &str) -> Option<String> {
    if !segment.contains('%') {
        return Some(segment.to_string());
    }
    let bytes = segment.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = (*bytes.get(i + 1)? as char).to_digit(16)?;
            let lo = (*bytes.get(i + 2)? as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn strip_route_extensions(name: &str) -> &str {
    let mut stem = name;
    loop {
        match ROUTE_EXTENSIONS.iter().find_map(|ext| stem.strip_suffix(ext)) {
            Some(shorter) => stem = shorter,
            None => return stem,
        }
    }
}

/// Strips surrounding whitespace, the query string and the fragment from an
/// endpoint URL or path (`" /a/b?x=1#y "` -> `"/a/b"`).
pub fn strip_endpoint_query(endpoint: &str) -> &str {
    endpoint.trim().split('?').next().unwrap_or("").split('#').next().unwrap_or("")
}

/// Returns `endpoint` (already stripped by [`strip_endpoint_query`]) with a
/// guaranteed leading `/`.
pub fn normalize_endpoint_path(endpoint: &str) -> String {
    if endpoint.starts_with('/') {
        endpoint.to_string()
    } else {
        format!("/{}", endpoint)
    }
}

/// Matches an endpoint against one allowlist / endpoints-config pattern.
///
/// `clean_endpoint` is the output of [`strip_endpoint_query`] and
/// `norm_endpoint` its [`normalize_endpoint_path`] form. Patterns are exact
/// paths (`/api/cart`), prefix globs (`/api/*` or `/api*`, which match
/// `/api` itself and anything under `/api/`), or `*` / `/*` (everything).
///
/// Returns `None` when the pattern does not match, otherwise a specificity
/// where higher is more specific: `usize::MAX` for an exact match, and the
/// prefix length plus one for globs (so `*` is 1 and the longest prefix wins).
pub fn endpoint_pattern_specificity(
    clean_endpoint: &str,
    norm_endpoint: &str,
    pattern: &str,
) -> Option<usize> {
    let p = pattern.trim();
    if p == "*" || p == "/*" {
        return Some(1);
    }
    let norm_pattern = normalize_endpoint_path(p);
    if norm_endpoint == norm_pattern || clean_endpoint == p {
        return Some(usize::MAX);
    }
    if p.ends_with('*') {
        let prefix = norm_pattern.trim_end_matches('*').trim_end_matches('/');
        if norm_endpoint == prefix || norm_endpoint.starts_with(&format!("{}/", prefix)) {
            return Some(prefix.len() + 1);
        }
    }
    None
}

/// 6. RPC Allowlist Matching
/// Checks whether a given RPC endpoint matches any pattern in the configured allowed RPC allowlist.
pub fn is_rpc_allowed(endpoint: &str, allowed_rpcs: &[String]) -> bool {
    let clean_endpoint = strip_endpoint_query(endpoint);
    let norm_endpoint = normalize_endpoint_path(clean_endpoint);
    allowed_rpcs.iter().any(|pattern| {
        endpoint_pattern_specificity(clean_endpoint, &norm_endpoint, pattern).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_path_normalizes_to_a_rooted_path_without_a_trailing_slash() {
        assert_eq!(normalize_base_path(""), "");
        assert_eq!(normalize_base_path(" / "), "");
        assert_eq!(normalize_base_path("_aether"), "/_aether");
        assert_eq!(normalize_base_path("/_aether/"), "/_aether");
        assert_eq!(normalize_base_path("/apps/demo"), "/apps/demo");
    }

    #[test]
    fn apply_base_path_prefixes_app_routes_only() {
        let bp = "/_aether";
        assert_eq!(apply_base_path("/jsx/05_scroll", bp), "/_aether/jsx/05_scroll");
        assert_eq!(apply_base_path("jsx/lazy_feed_item.pb", bp), "/_aether/jsx/lazy_feed_item.pb");
        assert_eq!(apply_base_path("/", bp), "/_aether/");
        assert_eq!(apply_base_path("/index?x=1#y", bp), "/_aether/index?x=1#y");
        // Already under the base path, including its root and query forms.
        assert_eq!(apply_base_path("/_aether/jsx/x", bp), "/_aether/jsx/x");
        assert_eq!(apply_base_path("/_aether", bp), "/_aether");
        assert_eq!(apply_base_path("/_aether?x=1", bp), "/_aether?x=1");
        // A sibling that merely shares the prefix is not under it.
        assert_eq!(apply_base_path("/_aetherx/y", bp), "/_aether/_aetherx/y");
        // Left alone.
        assert_eq!(apply_base_path("", bp), "");
        assert_eq!(apply_base_path("#top", bp), "#top");
        assert_eq!(apply_base_path("https://x.test/a", bp), "https://x.test/a");
        assert_eq!(apply_base_path("aether://jsx/a", bp), "aether://jsx/a");
        assert_eq!(apply_base_path("//x.test/a", bp), "//x.test/a");
        assert_eq!(apply_base_path("/jsx/x", ""), "/jsx/x");
        assert_eq!(apply_base_path("/jsx/x", "/"), "/jsx/x");
    }

    #[test]
    fn test_normalize_canonical_route() {
        assert_eq!(normalize_canonical_route(""), "/");
        assert_eq!(normalize_canonical_route("/"), "/");
        assert_eq!(normalize_canonical_route("index"), "/index");
        assert_eq!(normalize_canonical_route("/index.html"), "/index");
        assert_eq!(normalize_canonical_route("settings.tsx"), "/settings");
        assert_eq!(normalize_canonical_route("/settings.kt"), "/settings");
        assert_eq!(normalize_canonical_route("/settings.dart"), "/settings");
        assert_eq!(normalize_canonical_route("/docs/intro.md"), "/docs/intro");
        assert_eq!(normalize_canonical_route("/api/v1/user.pb"), "/api/v1/user");
        assert_eq!(normalize_canonical_route("./shop/products/item.json"), "/shop/products/item");
        assert_eq!(normalize_canonical_route("/shop/products/../cart"), "/shop/cart");
        assert_eq!(normalize_canonical_route("/a/./b/../../c/d"), "/c/d");
        assert_eq!(normalize_canonical_route("/search?query=aether#top"), "/search");
    }

    #[test]
    fn test_resolve_canonical_url_protocols_and_anchors() {
        assert_eq!(
            resolve_canonical_url("https://example.com/api", "/docs"),
            "https://example.com/api"
        );
        assert_eq!(
            resolve_canonical_url("mailto:support@aether.dev", "/docs"),
            "mailto:support@aether.dev"
        );
        assert_eq!(resolve_canonical_url("tel:+1234567890", "/docs"), "tel:+1234567890");
        assert_eq!(
            resolve_canonical_url("//cdn.aether.dev/script.js", "/docs"),
            "//cdn.aether.dev/script.js"
        );
        assert_eq!(resolve_canonical_url("#section-1", "/docs/intro"), "#section-1");
        assert_eq!(resolve_canonical_url("javascript:alert(1)", "/docs"), "#");
        assert_eq!(resolve_canonical_url("data:text/html,<script>evil()</script>", "/docs"), "#");
        assert_eq!(resolve_canonical_url("vbscript:msgbox(1)", "/docs"), "#");
    }

    #[test]
    fn test_resolve_canonical_url_document_links() {
        assert_eq!(resolve_canonical_url("guide.md", "/docs/intro"), "/docs/guide");
        assert_eq!(resolve_canonical_url("../pricing.tsx", "/shop/products/item"), "/shop/pricing");
        assert_eq!(resolve_canonical_url("../about.tsx", "/shop/cart"), "/about");
        assert_eq!(
            resolve_canonical_url("./details.md?tab=spec#desc", "/products/item"),
            "/products/details?tab=spec#desc"
        );
        assert_eq!(resolve_canonical_url("/absolute/page.tsx", "/products/item"), "/absolute/page");
        assert_eq!(
            resolve_canonical_url("primitives", "/_aether/docs/"),
            "/_aether/docs/primitives"
        );
        assert_eq!(
            resolve_canonical_url("./android.md", "/_aether/docs/"),
            "/_aether/docs/android"
        );
        assert_eq!(
            resolve_canonical_url("primitives", "/_aether/docs/index"),
            "/_aether/docs/primitives"
        );
    }

    #[test]
    fn test_resolve_canonical_url_static_assets() {
        assert_eq!(resolve_canonical_url("logo.png", "/docs/intro"), "/docs/logo.png");
        assert_eq!(
            resolve_canonical_url("editor.html", "/studio/components/"),
            "/studio/components/editor.html"
        );
        assert_eq!(
            resolve_canonical_url("./editor.html", "/studio/components/CodeMirror"),
            "/studio/components/editor.html"
        );
        assert_eq!(
            resolve_canonical_url("../assets/styles.css", "/shop/products/item"),
            "/shop/assets/styles.css"
        );
        assert_eq!(
            resolve_canonical_url("/static/fonts/inter.woff2", "/"),
            "/static/fonts/inter.woff2"
        );
        assert_eq!(resolve_canonical_url("./hero.webp?v=1", "/landing"), "/hero.webp?v=1");
    }

    #[test]
    fn test_is_route_trusted() {
        let trusted = vec![
            "index.tsx".to_string(),
            "_aether/docs/*".to_string(),
            "docs/*".to_string(),
            "jsx/*".to_string(),
            "compose/*".to_string(),
        ];

        assert!(is_route_trusted("index", &trusted));
        assert!(is_route_trusted("/index", &trusted));
        assert!(is_route_trusted("index.tsx", &trusted));
        assert!(is_route_trusted("/index.tsx", &trusted));
        assert!(is_route_trusted("", &trusted));
        assert!(is_route_trusted("/", &trusted));
        assert!(is_route_trusted("docs/guide", &trusted));
        assert!(is_route_trusted("/docs/guide", &trusted));
        assert!(is_route_trusted("_aether/docs", &trusted));
        assert!(is_route_trusted("/_aether/docs", &trusted));
        assert!(is_route_trusted("/_aether/docs/", &trusted));
        assert!(is_route_trusted("/_aether/docs/guide", &trusted));
        assert!(is_route_trusted("jsx/01_layout", &trusted));
        assert!(is_route_trusted("/compose/demo", &trusted));

        assert!(!is_route_trusted("untrusted", &trusted));
        assert!(!is_route_trusted("/profile", &trusted));
        assert!(!is_route_trusted("api/data", &trusted));
    }

    #[test]
    fn test_is_studio_framework_route() {
        // An app's own `/studio` is an ordinary route; Aether Studio is only `/_aether/studio`.
        assert!(!is_studio_framework_route("/studio"));
        assert!(!is_studio_framework_route("/studio/index.tsx"));
        assert!(is_studio_framework_route("/_aether/studio"));
        assert!(is_studio_framework_route("/_aether/studio/index.html"));
        assert!(is_studio_framework_route("/_aether/studio/components/editor.html"));
        assert!(!is_studio_framework_route("/studiox"));
        assert!(!is_studio_framework_route("/elsewhere/studio"));
        assert!(!is_studio_framework_route("/_aether/studio/../admin"));
    }

    #[test]
    fn test_route_trust_key() {
        let key = |r: &str| route_trust_key(r);
        assert_eq!(key("").as_deref(), Some("index"));
        assert_eq!(key("/").as_deref(), Some("index"));
        assert_eq!(key("/index.html").as_deref(), Some("index"));
        assert_eq!(key("/jsx/x.tsx?tab=1#top").as_deref(), Some("jsx/x"));
        assert_eq!(key("/admin/../jsx/x").as_deref(), Some("jsx/x"));
        assert_eq!(key("/%6Asx/01%5Flayout").as_deref(), Some("jsx/01_layout"));
        assert_eq!(key("/jsx/%2e%2e/admin").as_deref(), Some("admin"));
        assert_eq!(key("/docs.md/x").as_deref(), Some("docs.md/x"));

        for refused in [
            "//evil.example/jsx/x",
            "https://evil.example/jsx/x",
            "/jsx//x",
            "/..",
            "/jsx/%2e%2e/%2e%2e/x",
            "/jsx%2F..%2Fadmin",
            "/jsx%5C..%5Cadmin",
            "/jsx\\..\\admin",
            "/jsx/%",
            "/jsx/%2",
            "/jsx/%zz",
            "/jsx/%252e%252e/x",
            "/jsx/%3Fx",
            "/jsx/%00",
            "/jsx/\u{0}",
            "/%C3%28",
            "/.tsx",
        ] {
            assert_eq!(key(refused), None, "{refused:?} must have no trust key");
        }
    }

    #[test]
    fn test_route_pattern_forms() {
        let trusted = |route: &str, pattern: &str| is_route_trusted(route, &[pattern.to_string()]);
        assert!(trusted("/anything/at/all", "*"));
        assert!(trusted("/anything/at/all", "/*"));
        assert!(!trusted("/index", ""));
        assert!(!trusted("/index", "   "));
        assert!(trusted("/docs", "docs*"));
        assert!(trusted("/docs/a/b", "docs*"));
        assert!(!trusted("/docsx", "docs*"));
        assert!(trusted("/docs", "docs/*"));
        assert!(!trusted("/docsx", "docs/*"));
        assert!(trusted("/team", "/team/"));
        assert!(trusted("/team/", "team.tsx"));
        assert!(!trusted("/team/x", "/team/"));
        assert!(!trusted("/a/b/c", "a//b/*"));
        assert!(!trusted("/x/y", "../x/*"));
        assert!(!trusted("/JSX/x", "jsx/*"));
    }

    #[test]
    fn test_markdown_mounts_automatic_trust() {
        let mounts = vec![serde_json::json!({
            "dir": "docs",
            "route": "/docs",
            "home_route": "/index"
        })];
        let mut trusted = vec!["index.tsx".to_string()];
        extend_trusted_routes_with_markdown_mounts(&mut trusted, &mounts, "/_aether");

        assert!(is_route_trusted("/docs", &trusted));
        assert!(is_route_trusted("/docs/quickstart", &trusted));
        assert!(is_route_trusted("/docs/quickstart.md", &trusted));
        assert!(is_route_trusted("/_aether/docs", &trusted));
        assert!(is_route_trusted("/_aether/docs/quickstart", &trusted));
        assert!(!is_route_trusted("/docsx", &trusted));
        assert!(!is_route_trusted("/docs/.md", &trusted));
        assert!(!is_route_trusted("//evil.example/docs/quickstart", &trusted));

        assert!(is_markdown_mount_route("/docs/quickstart", &mounts, "/_aether"));
        assert!(is_markdown_mount_route("/_aether/docs/quickstart", &mounts, "/_aether"));
        assert!(!is_markdown_mount_route("/untrusted", &mounts, "/_aether"));
        assert!(!is_markdown_mount_route("/docs/../untrusted", &mounts, "/_aether"));
    }
}
