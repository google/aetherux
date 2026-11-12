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

// Server-side JIT compiler orchestrator for mode="aether" (Zero-VDOM)

static EAGER_BUNDLE_URL_CACHE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn reload_offline_bundle_cache() {
    if let Ok(mut guard) = EAGER_BUNDLE_URL_CACHE.write() {
        *guard = None;
    }
    crate::jit::web::reload_web_head_config_cache();
}

pub fn resolve_offline_bundle_url_from_dir(bundles_dir: &std::path::Path) -> String {
    let mut resolved_url = String::new();

    if bundles_dir.exists() {
        // 1. Check for bundle.web.latest.json (or legacy latest_web.json) first to resolve exact
        //    canonical bundle
        for latest_name in ["bundle.web.latest.json", "latest_web.json"] {
            let latest_file = bundles_dir.join(latest_name);
            if !latest_file.exists() {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(&latest_file) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(h) = v
                        .get("bundle_id")
                        .or_else(|| v.get("bundle_hash"))
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        for candidate in
                            [format!("bundle.web.{}.json", h), format!("bundle_web.{}.json", h)]
                        {
                            if bundles_dir.join(&candidate).exists() {
                                resolved_url = format!("/_aether/bundles/{}", candidate);
                                break;
                            }
                        }
                    }
                }
            }
            if !resolved_url.is_empty() {
                break;
            }
        }

        // 2. Fallback: Find newest bundle.web.<hash>.json (or legacy bundle_web.<hash>.json) by
        //    mtime
        if resolved_url.is_empty() {
            let mut best_file: Option<(String, std::time::SystemTime)> = None;
            if let Ok(entries) = std::fs::read_dir(bundles_dir) {
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().to_string();
                    let is_hashed_web_bundle = (fname.starts_with("bundle.web.")
                        || fname.starts_with("bundle_web."))
                        && fname.ends_with(".json")
                        && fname != "bundle.web.latest.json";
                    if is_hashed_web_bundle {
                        let mtime = entry
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        match &best_file {
                            Some((_, best_mtime)) => {
                                if mtime > *best_mtime {
                                    best_file = Some((fname, mtime));
                                }
                            }
                            None => {
                                best_file = Some((fname, mtime));
                            }
                        }
                    }
                }
            }
            if let Some((fname, _)) = best_file {
                resolved_url = format!("/_aether/bundles/{}", fname);
            } else if bundles_dir.join("bundle.web.latest.json").exists() {
                resolved_url = "/_aether/bundles/bundle.web.latest.json".to_string();
            }
        }
    }

    resolved_url
}

pub fn resolve_offline_bundle_url() -> String {
    if let Ok(guard) = EAGER_BUNDLE_URL_CACHE.read() {
        if let Some(ref cached) = *guard {
            return cached.clone();
        }
    }

    let bundles_dir = crate::config::server_paths().dist_dir.join("_aether/bundles");
    let resolved_url = resolve_offline_bundle_url_from_dir(&bundles_dir);

    if let Ok(mut guard) = EAGER_BUNDLE_URL_CACHE.write() {
        *guard = Some(resolved_url.clone());
    }

    resolved_url
}

static STYLES_METADATA_CACHE: std::sync::RwLock<Option<(String, String)>> =
    std::sync::RwLock::new(None);
static HEADLESS_STYLE_CONTEXT_INITIALIZED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn is_valid_style_hash(h: &str) -> bool {
    h.len() >= 6 && h.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn reload_styles_metadata_cache() {
    let paths = crate::config::server_paths();
    invalidate_and_reload_styles_cache(&paths.project_root, &paths.dist_dir.to_string_lossy());
}

pub fn invalidate_and_reload_styles_cache(project_root: &std::path::Path, dist_dir_str: &str) {
    if let Ok(mut guard) = STYLES_METADATA_CACHE.write() {
        *guard = None;
    }
    if let Ok(mut guard) = crate::jit::IN_MEMORY_CSS_CACHE.write() {
        *guard = None;
    }
    HEADLESS_STYLE_CONTEXT_INITIALIZED.store(false, std::sync::atomic::Ordering::Release);
    let _ = init_styles_cache(project_root, dist_dir_str);
}

/// Seeds `aether_render_lib::configure_headless_style_context` with the application's
/// compiled `StyleSheet` rules (`style_rules.latest.pb` or transcoded source styles)
/// and `DesignTokens` wire bytes (`tokens.pb`) so JIT route audits in `aether_server`
/// evaluate CSS class selectors and light/dark tokens identically to `aether_bundler`.
pub fn sync_headless_style_context(project_root: &std::path::Path, dist_dir_str: &str) {
    use aether_web_ssr::ProtoParse as _;
    let pub_path = std::path::PathBuf::from(dist_dir_str);
    let dist_dir = if pub_path.is_absolute() { pub_path } else { project_root.join(pub_path) };
    let styles_dir_name = crate::jit::web::get_styles_dir_name();
    let clean_styles_dir = styles_dir_name.trim_start_matches('/');
    let styles_dir = dist_dir.join(clean_styles_dir);
    let app_cfg = crate::config::get_cached_app_config();
    let src_rel = if app_cfg.src.is_empty() { "src" } else { app_cfg.src.trim_start_matches("./") };
    let app_src_dir = if !app_cfg.base_dir.as_os_str().is_empty() {
        app_cfg.base_dir.join(src_rel)
    } else {
        project_root.join(src_rel)
    };

    let rules_pb_path = styles_dir.join(aether_common::native_assets::STYLE_RULES_FILE);
    let rules_mtime = rules_pb_path.metadata().and_then(|m| m.modified()).ok();
    let css_sources_newer = app_cfg.app_styles.global_styles.iter().any(|rel| {
        let p = app_src_dir.join(rel.trim_start_matches('/'));
        let src_mtime = p.metadata().and_then(|m| m.modified()).ok();
        crate::jit::sources_newer_than(src_mtime, rules_mtime)
    });

    let stylesheet = if !css_sources_newer {
        std::fs::read(&rules_pb_path)
            .ok()
            .and_then(|bytes| layout_rust_proto::StyleSheet::parse(&bytes).ok())
    } else {
        None
    }
    .or_else(|| {
        if app_src_dir.exists() && !app_cfg.app_styles.global_styles.is_empty() {
            let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
                aether_web_ssr::css::CompilationMode::Development,
            );
            Some(
                aether_web_ssr::css::build_global_style_bundle_with_config(
                    &app_cfg.app_styles.global_styles,
                    Some(&app_src_dir),
                    None,
                    &registry,
                    app_cfg.get_compiler_profile(),
                    &app_cfg.framework_styles,
                )
                .proto_stylesheet,
            )
        } else {
            None
        }
    });

    let mut token_candidates = Vec::new();
    if let Some(ref tok_rel) = app_cfg.app_styles.tokens {
        if let Some(stem) = std::path::Path::new(tok_rel).file_stem().and_then(|s| s.to_str()) {
            token_candidates.push(dist_dir.join("styles").join(format!("{stem}.pb")));
        }
    }
    token_candidates.push(dist_dir.join("styles/tokens.pb"));
    token_candidates.push(dist_dir.join("styles/tutorial_tokens.pb"));
    token_candidates.push(styles_dir.join("tokens.web.latest.pb"));
    token_candidates.push(styles_dir.join("tokens.android.latest.pb"));
    token_candidates.push(styles_dir.join("tokens.ios.latest.pb"));

    let tokens_bytes = token_candidates
        .into_iter()
        .find_map(|cand| std::fs::read(&cand).ok().filter(|bytes| !bytes.is_empty()));

    aether_render_lib::configure_headless_style_context(
        stylesheet.as_ref().map(protobuf::AsView::as_view),
        tokens_bytes.as_deref(),
    );
    HEADLESS_STYLE_CONTEXT_INITIALIZED.store(true, std::sync::atomic::Ordering::Release);
}

pub fn ensure_headless_style_context(project_root: &std::path::Path, dist_dir_str: &str) {
    if !HEADLESS_STYLE_CONTEXT_INITIALIZED.load(std::sync::atomic::Ordering::Acquire) {
        sync_headless_style_context(project_root, dist_dir_str);
    }
}

pub fn init_styles_cache(
    project_root: &std::path::Path,
    dist_dir_str: &str,
) -> Result<(String, String), String> {
    let pub_path = std::path::PathBuf::from(dist_dir_str);
    let dist_dir = if pub_path.is_absolute() { pub_path } else { project_root.join(pub_path) };
    let styles_dir_name = crate::jit::web::get_styles_dir_name();
    let clean_styles_dir = styles_dir_name.trim_start_matches('/');
    let styles_dir = dist_dir.join(clean_styles_dir);

    let mut main_style: Option<(std::time::SystemTime, String, String)> = None;
    let mut loaded_count = 0;

    let latest_path = styles_dir.join("aether.latest.css");
    let latest_css_content = std::fs::read_to_string(&latest_path).ok();

    if let Ok(entries) = std::fs::read_dir(&styles_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("css") {
                let fname = entry.file_name().to_string_lossy().to_string();
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(mut guard) = crate::jit::IN_MEMORY_CSS_CACHE.write() {
                        if guard.is_none() {
                            *guard = Some(std::collections::HashMap::new());
                        }
                        if let Some(ref mut map) = *guard {
                            map.insert(fname.clone(), text.clone());
                            if let Some(clean) = fname.strip_suffix(".css") {
                                map.insert(clean.to_string(), text.clone());
                            }
                            if fname.starts_with("aether.")
                                && fname.ends_with(".css")
                                && fname != "aether.css"
                                && fname != "aether.latest.css"
                                && !fname.starts_with("aether-")
                            {
                                if let Some(h) = fname
                                    .strip_prefix("aether.")
                                    .and_then(|s| s.strip_suffix(".css"))
                                {
                                    if is_valid_style_hash(h) {
                                        map.insert(h.to_string(), text.clone());
                                        let mtime = entry
                                            .metadata()
                                            .and_then(|m| m.modified())
                                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                                        let is_latest_match =
                                            latest_css_content.as_deref() == Some(&text);
                                        let is_newer = is_latest_match
                                            || main_style
                                                .as_ref()
                                                .map(|(t, _, _)| mtime > *t)
                                                .unwrap_or(true);
                                        if is_newer {
                                            let style_url =
                                                format!("/_aether/styles/aether.{}.css", h);
                                            if let Ok(mut sg) = STYLES_METADATA_CACHE.write() {
                                                *sg = Some((h.to_string(), style_url));
                                            }
                                            main_style = Some((
                                                if is_latest_match {
                                                    std::time::SystemTime::now()
                                                } else {
                                                    mtime
                                                },
                                                text.clone(),
                                                h.to_string(),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    loaded_count += 1;
                }
            }
        }
    }

    sync_headless_style_context(project_root, dist_dir_str);

    if let Some((_mtime, text, hash)) = main_style {
        println!(
            "🎨 [Styles Cache] Initialized active stylesheet 'aether.{}.css' (total pre-warmed: {}) from '{}'",
            hash,
            loaded_count,
            styles_dir.display()
        );
        Ok((text, hash))
    } else if loaded_count > 0 {
        println!(
            "🎨 [Styles Cache] Loaded {} stylesheets from '{}' (no active application hash found)",
            loaded_count,
            styles_dir.display()
        );
        Ok(("".to_string(), "".to_string()))
    } else {
        Err(format!(
            "⚠️ [Server Warning] Required stylesheets were not found in '{}'.",
            styles_dir.display()
        ))
    }
}

pub fn resolve_styles_metadata() -> (Option<String>, Option<String>) {
    if let Ok(guard) = STYLES_METADATA_CACHE.read() {
        if let Some(ref cached) = *guard {
            if is_valid_style_hash(&cached.0) {
                return (Some(cached.0.clone()), Some(cached.1.clone()));
            }
        }
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_styles_metadata() {
        let (hash, url) = resolve_styles_metadata();
        // In hermetic Forge test sandbox, dist styles may not exist, but function must not panic.
        if let Some(h) = hash {
            assert!(!h.is_empty());
            assert!(url.unwrap().contains(&h));
        }
    }

    #[test]
    fn test_resolve_offline_bundle_url_from_dir_handles_bundle_web_naming() {
        let tmp = std::env::temp_dir()
            .join(format!("aether_offline_bundle_resolve_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        assert_eq!(resolve_offline_bundle_url_from_dir(&tmp), "");

        // 1. Canonical bundler output: bundle.web.latest.json + bundle.web.<hash>.json
        std::fs::write(
            tmp.join("bundle.web.latest.json"),
            r#"{"bundle_id":"deadbeef","bundle_hash":"deadbeef","routes":{}}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("bundle.web.deadbeef.json"),
            r#"{"bundle_id":"deadbeef","bundle_hash":"deadbeef","routes":{}}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_offline_bundle_url_from_dir(&tmp),
            "/_aether/bundles/bundle.web.deadbeef.json"
        );

        // 2. Directory scan fallback when latest pointer is absent
        let _ = std::fs::remove_file(tmp.join("bundle.web.latest.json"));
        assert_eq!(
            resolve_offline_bundle_url_from_dir(&tmp),
            "/_aether/bundles/bundle.web.deadbeef.json"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
