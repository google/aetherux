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

//! Route and source-file resolution, request classification and the lenient `Query` extractor.

use super::*;

pub struct Query<T>(pub T);

#[derive(Debug, Clone)]
pub struct ResolvedRouteSource {
    pub abs_path: std::path::PathBuf,
    pub rel_path: String,
    pub canonical_route: String,
}

pub fn resolve_markdown_mount_file(
    app_cfg: &crate::config::AppConfig,
    project_root: &std::path::Path,
    src_root: &std::path::Path,
    raw_route: &str,
) -> Option<(std::path::PathBuf, String, String)> {
    let stripped_raw = crate::config::strip_base_path_with(raw_route, &app_cfg.base_path);
    if sanitize_relative_path(stripped_raw).is_none() {
        return None;
    }
    let clean_route = stripped_raw.trim_start_matches("./").trim_start_matches('/');
    let route_without_ext = clean_route
        .strip_suffix(".md")
        .or_else(|| clean_route.strip_suffix(".html"))
        .unwrap_or(clean_route);

    for mount in &app_cfg.markdown_mounts {
        let m_route =
            mount.get("route").and_then(|r| r.as_str()).unwrap_or("/docs").trim_start_matches('/');
        let m_dir =
            mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs").trim_start_matches('/');

        let sub_path_opt = if route_without_ext == m_route {
            Some("")
        } else if let Some(sub) = route_without_ext.strip_prefix(&format!("{}/", m_route)) {
            Some(sub)
        } else if route_without_ext == m_dir {
            Some("")
        } else if let Some(sub) = route_without_ext.strip_prefix(&format!("{}/", m_dir)) {
            Some(sub)
        } else if route_without_ext == "_aetherux/docs" {
            Some("")
        } else if let Some(sub) = route_without_ext.strip_prefix("_aetherux/docs/") {
            Some(sub)
        } else if route_without_ext == "docs" {
            Some("")
        } else if let Some(sub) = route_without_ext.strip_prefix("docs/") {
            Some(sub)
        } else {
            None
        };

        if let Some(sub) = sub_path_opt {
            let candidate_dirs = [
                src_root.join(m_dir),
                project_root.join(m_dir),
                app_cfg.base_dir.join(m_dir),
                app_cfg.base_dir.join("src").join(m_dir),
            ];

            let candidate_files = if sub.is_empty() || sub == "index" || sub == "README" {
                let mut v = Vec::new();
                for dir in &candidate_dirs {
                    v.push(dir.join("index.md"));
                    v.push(dir.join("README.md"));
                }
                v
            } else {
                let mut v = Vec::new();
                for dir in &candidate_dirs {
                    v.push(dir.join(format!("{}.md", sub)));
                    v.push(dir.join(sub).join("index.md"));
                }
                v
            };

            for f in candidate_files {
                if f.is_file() {
                    let canonical_route = if sub.is_empty() || sub == "index" || sub == "README" {
                        format!("/{}", m_route.trim_start_matches('/'))
                    } else {
                        format!("/{}/{}", m_route.trim_start_matches('/'), sub)
                    };
                    let rel_path = match f.strip_prefix(src_root) {
                        Ok(p) => p.to_string_lossy().to_string(),
                        Err(_) => match f.strip_prefix(project_root) {
                            Ok(p) => p.to_string_lossy().to_string(),
                            Err(_) => format!(
                                "{}/{}",
                                m_dir,
                                f.file_name().unwrap_or_default().to_string_lossy()
                            ),
                        },
                    };
                    return Some((f, rel_path, canonical_route));
                }
            }
        }
    }
    None
}

pub fn resolve_route_to_source_file(
    src_root: &std::path::Path,
    raw_route: &str,
) -> Option<ResolvedRouteSource> {
    if sanitize_relative_path(raw_route).is_none() {
        return None;
    }
    let app_cfg = crate::config::get_cached_app_config();
    let project_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| src_root.to_path_buf());

    if let Some((abs_path, rel_path, canonical_route)) =
        resolve_markdown_mount_file(&app_cfg, &project_root, src_root, raw_route)
    {
        return Some(ResolvedRouteSource { abs_path, rel_path, canonical_route });
    }

    let clean_route = raw_route.trim_start_matches("./").trim_start_matches('/').to_string();
    let route_clean_stem = clean_route
        .strip_suffix(".a2ui.jsonl")
        .or_else(|| clean_route.strip_suffix(".a2ui.json"))
        .or_else(|| clean_route.strip_suffix(".tsx"))
        .or_else(|| clean_route.strip_suffix(".kt"))
        .or_else(|| clean_route.strip_suffix(".swift"))
        .or_else(|| clean_route.strip_suffix(".dart"))
        .or_else(|| clean_route.strip_suffix(".md"))
        .or_else(|| clean_route.strip_suffix(".html"))
        .unwrap_or(&clean_route);

    let candidates: &[&str] =
        &[".tsx", ".kt", ".swift", ".dart", ".md", ".html", ".a2ui.json", ".a2ui.jsonl"];

    if route_clean_stem.is_empty() {
        for ext in candidates {
            let candidate_name = format!("index{}", ext);
            let candidate_path = src_root.join(&candidate_name);
            if candidate_path.exists() {
                return Some(ResolvedRouteSource {
                    abs_path: candidate_path,
                    rel_path: candidate_name,
                    canonical_route: "index".to_string(),
                });
            }
        }
        return None;
    }

    // 1. Direct file candidate (<stem>.tsx, <stem>.kt, <stem>.html)
    for ext in candidates {
        let candidate_rel = format!("{}{}", route_clean_stem, ext);
        let candidate_path = src_root.join(&candidate_rel);
        if candidate_path.exists() {
            return Some(ResolvedRouteSource {
                abs_path: candidate_path,
                rel_path: candidate_rel,
                canonical_route: route_clean_stem.to_string(),
            });
        }
    }

    // 2. Index inside folder candidate (<stem>/index.tsx, <stem>/index.kt, <stem>/index.html)
    for ext in candidates {
        let candidate_rel = format!("{}/index{}", route_clean_stem, ext);
        let candidate_path = src_root.join(&candidate_rel);
        if candidate_path.exists() {
            return Some(ResolvedRouteSource {
                abs_path: candidate_path,
                rel_path: candidate_rel,
                canonical_route: format!("{}/index", route_clean_stem),
            });
        }
    }

    None
}

pub fn resolve_source_file_to_canonical_route(file_rel_path: &str) -> String {
    let app_cfg = crate::config::get_cached_app_config();
    let clean_rel = file_rel_path.trim_start_matches('/');

    // 1. Check dynamic markdown mounts from aether_app_config.json
    for mount in &app_cfg.markdown_mounts {
        let m_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("").trim_matches('/');
        let m_route =
            mount.get("route").and_then(|r| r.as_str()).unwrap_or("").trim_end_matches('/');
        if !m_dir.is_empty() && !m_route.is_empty() {
            if clean_rel == m_dir || clean_rel.starts_with(&format!("{}/", m_dir)) {
                let sub = if clean_rel == m_dir {
                    ""
                } else {
                    clean_rel[m_dir.len()..].trim_start_matches('/')
                };
                let stem =
                    sub.strip_suffix(".md").or_else(|| sub.strip_suffix(".html")).unwrap_or(sub);
                return if stem.is_empty() || stem == "index" || stem == "README" {
                    if m_route.starts_with('/') {
                        m_route.to_string()
                    } else {
                        format!("/{}", m_route)
                    }
                } else {
                    let base =
                        if m_route.starts_with('/') { m_route } else { &format!("/{}", m_route) };
                    format!("{}/{}", base, stem)
                };
            }
        }
    }

    // 2. Check custom route mappings in app_cfg
    for (route_prefix, target_dir) in &app_cfg.routes {
        let t_clean = target_dir.trim_matches('/');
        let r_clean = route_prefix.trim_end_matches('/');
        if !t_clean.is_empty() && !r_clean.is_empty() {
            if clean_rel == t_clean || clean_rel.starts_with(&format!("{}/", t_clean)) {
                let sub = if clean_rel == t_clean {
                    ""
                } else {
                    clean_rel[t_clean.len()..].trim_start_matches('/')
                };
                let mut stem = sub;
                for ext in &[".tsx", ".kt", ".kts", ".swift", ".dart", ".html", ".json", ".md"] {
                    if let Some(s) = stem.strip_suffix(ext) {
                        stem = s;
                        break;
                    }
                }
                return if stem.is_empty() || stem == "index" {
                    if r_clean.is_empty() {
                        "/".to_string()
                    } else if r_clean.starts_with('/') {
                        r_clean.to_string()
                    } else {
                        format!("/{}", r_clean)
                    }
                } else {
                    let base =
                        if r_clean.starts_with('/') { r_clean } else { &format!("/{}", r_clean) };
                    format!("{}/{}", base, stem)
                };
            }
        }
    }

    // 3. Default route derivation: strip extension, handle index
    let mut stem = clean_rel;
    for ext in &[".tsx", ".kt", ".kts", ".swift", ".dart", ".html", ".json", ".md"] {
        if let Some(s) = stem.strip_suffix(ext) {
            stem = s;
            break;
        }
    }
    if stem == "index" || stem.is_empty() {
        return "/index".to_string();
    }
    if let Some(parent) = stem.strip_suffix("/index") {
        return format!("/{}", parent);
    }
    format!("/{}", stem)
}

pub fn wrap_html_in_layout_response(title: &str, html: &str) -> Result<Vec<u8>, String> {
    let mut screen = UIScreen::new();
    screen.set_title(title.to_string());
    let mut root = UINode::new();
    root.set_id("ae_html_content_root".to_string());
    root.set_type(NodeType::Html);
    root.set_html_source(html.to_string());
    let mut full = layout_rust_proto::DimensionValue::new();
    full.set_percentage(1.0);
    root.layout_style_mut().set_width(full.clone());
    root.layout_style_mut().set_height(full);
    screen.set_root(root);

    let visual_tree_bytes =
        screen.serialize().map_err(|e| format!("Failed to serialize UIScreen: {:?}", e))?;

    let mut resp = LayoutResponse::new();
    let lfh = aether_common::lfh(&visual_tree_bytes);
    resp.set_lfh(lfh);
    let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
    resp.set_styles_hash(latest_hash_opt.unwrap_or_default());
    resp.set_dynamic_state(b"{}");
    resp.set_visual_tree(&visual_tree_bytes);

    resp.serialize().map_err(|e| format!("Failed to serialize LayoutResponse: {:?}", e))
}

pub(super) fn is_protobuf_request(
    headers: &axum::http::HeaderMap,
    query_format: Option<&str>,
) -> bool {
    if query_format == Some("pb") {
        return true;
    }
    if let Some(accept) = headers.get(axum::http::header::ACCEPT).and_then(|h| h.to_str().ok()) {
        if accept.contains("application/x-protobuf")
            || accept.contains("application/protobuf")
            || accept.contains("application/octet-stream")
        {
            return true;
        }
    }
    false
}

pub fn is_mobile_native_client(
    headers: &axum::http::HeaderMap,
    query_client: Option<&str>,
) -> bool {
    // 1. Explicit query override (?client=native or ?client=web)
    if let Some(c) = query_client {
        if c.eq_ignore_ascii_case("native") {
            return true;
        }
        if c.eq_ignore_ascii_case("web") {
            return false;
        }
    }

    // 2. Explicit native client header
    if let Some(val) = headers.get("x-aether-client").and_then(|h| h.to_str().ok()) {
        if val.eq_ignore_ascii_case("native") {
            return true;
        }
        if val.eq_ignore_ascii_case("web") {
            return false;
        }
    }

    // 3. Protobuf Accept header is uniquely requested by native mobile SDKs
    if let Some(accept) = headers.get(axum::http::header::ACCEPT).and_then(|h| h.to_str().ok()) {
        if accept.contains("application/x-protobuf") || accept.contains("application/protobuf") {
            return true;
        }
    }

    // 4. User-Agent analysis:
    // If it has a standard browser signature (Mozilla/5.0 with Safari, Chrome, Firefox, or Edge),
    // it is Web.
    if let Some(ua) = headers.get(axum::http::header::USER_AGENT).and_then(|h| h.to_str().ok()) {
        let is_browser = ua.contains("Mozilla")
            && (ua.contains("Safari")
                || ua.contains("Chrome")
                || ua.contains("Firefox")
                || ua.contains("Edge"));
        if is_browser {
            return false;
        }

        // Native HTTP networking runtimes on Android / iOS
        if ua.contains("Dalvik")
            || ua.contains("okhttp")
            || ua.contains("Android-HttpURLConnection")
            || ua.contains("CFNetwork")
            || ua.contains("Darwin")
        {
            return true;
        }
    }

    // 5. If it sends native client bundle id and is not a browser:
    if headers.contains_key("x-aether-client-bundle-id") {
        return true;
    }

    false
}

pub(super) fn url_decode(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '+' {
            result.push(' ');
        } else if c == '%' {
            let mut hex = String::new();
            if let Some(h1) = chars.next() {
                hex.push(h1);
            }
            if let Some(h2) = chars.next() {
                hex.push(h2);
            }
            if let Ok(b) = u8::from_str_radix(&hex, 16) {
                result.push(b as char);
            }
        } else {
            result.push(c);
        }
    }
    result
}

pub(super) fn is_content_hashed_path(path: &str) -> bool {
    if path.starts_with("/_aether/scripts/")
        || path.starts_with("/_aether/styles/")
        || path.starts_with("/_aether/icons/")
        || path.starts_with("/_aether/dict/")
    {
        return true;
    }
    if let Some(file_name) = path.rsplit('/').next() {
        let dot_parts: Vec<&str> = file_name.split('.').collect();
        if dot_parts.len() >= 3 {
            let candidate = dot_parts[dot_parts.len() - 2];
            if (candidate.len() == 8 || candidate.len() == 16 || candidate.len() == 32)
                && candidate.chars().all(|c| c.is_ascii_hexdigit())
            {
                return true;
            }
        }
        if let Some(stem) = file_name.rsplit_once('.').map(|(s, _)| s) {
            if let Some((_, candidate)) = stem.rsplit_once('-').or_else(|| stem.rsplit_once('_')) {
                if (candidate.len() == 8 || candidate.len() == 16 || candidate.len() == 32)
                    && candidate.chars().all(|c| c.is_ascii_hexdigit())
                {
                    return true;
                }
            }
        }
    }
    false
}

impl<S, T> axum::extract::FromRequestParts<S> for Query<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = axum::response::Response;

    fn from_request_parts<'a, 'b>(
        parts: &'a mut axum::http::request::Parts,
        _state: &'b S,
    ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        let raw_query = parts.uri.query().unwrap_or_default().to_string();
        async move {
            let mut map = std::collections::HashMap::new();
            for pair in raw_query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    map.insert(url_decode(k), url_decode(v));
                }
            }
            let json_val = serde_json::to_value(map).map_err(|e| {
                (axum::http::StatusCode::BAD_REQUEST, e.to_string()).into_response()
            })?;
            let val: T = serde_json::from_value(json_val).map_err(|e| {
                (axum::http::StatusCode::BAD_REQUEST, e.to_string()).into_response()
            })?;
            Ok(Query(val))
        }
    }
}
