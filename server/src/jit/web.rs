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

use std::collections::HashMap;

pub use crate::jit::native_views::{
    get_dist_native_views_dir, is_native_view_supported, reload_native_views_cache,
    render_native_view_def, substitute_native_view_template, NativeViewDef, NativeViewFormat,
    NATIVE_VIEWS_CACHE,
};
/// The parsed `client_versions.json` and the `aether.lock.json` component map
/// (native_views/README.md §5).
pub static CLIENT_VERSIONS_CACHE: std::sync::RwLock<
    Option<(crate::jit::client_versions::ClientVersions, HashMap<String, (String, u32)>)>,
> = std::sync::RwLock::new(None);
pub static CLIENT_VERSIONS_JSON_CACHE: std::sync::RwLock<Option<String>> =
    std::sync::RwLock::new(None);
static HOST_BRIDGE_JS_CACHE: std::sync::RwLock<Option<Option<String>>> =
    std::sync::RwLock::new(None);
static HOST_BRIDGE_HASH_CACHE: std::sync::RwLock<Option<Option<String>>> =
    std::sync::RwLock::new(None);
static WEB_HEAD_CONFIG_CACHE: std::sync::RwLock<
    Option<std::sync::Arc<aether_web_ssr::web::WebHeadConfig>>,
> = std::sync::RwLock::new(None);

pub fn reload_web_head_config_cache() {
    if let Ok(mut guard) = WEB_HEAD_CONFIG_CACHE.write() {
        *guard = None;
    }
}

pub fn reload_host_bridge_cache() {
    if let Ok(mut guard) = HOST_BRIDGE_JS_CACHE.write() {
        *guard = None;
    }
    if let Ok(mut guard) = HOST_BRIDGE_HASH_CACHE.write() {
        *guard = None;
    }
}

static PLUGIN_HASHES_CACHE: std::sync::RwLock<
    Option<std::collections::HashMap<String, Option<String>>>,
> = std::sync::RwLock::new(None);

pub fn reload_plugin_hashes_cache() {
    if let Ok(mut guard) = PLUGIN_HASHES_CACHE.write() {
        *guard = None;
    }
    reload_web_head_config_cache();
}

pub fn resolve_plugin_hash(plugin_name: &str) -> Option<String> {
    if let Ok(guard) = PLUGIN_HASHES_CACHE.read() {
        if let Some(ref map) = *guard {
            if let Some(cached) = map.get(plugin_name) {
                return cached.clone();
            }
        }
    }

    // 1. Prioritize authoritative compile-time embedded web asset
    let cand_keys = [
        format!("_aether/scripts/plugins/{}.js", plugin_name),
        format!("scripts/plugins/{}.js", plugin_name),
        format!("plugins/{}.js", plugin_name),
    ];
    for key in &cand_keys {
        if let Some((content, _)) = aether_web_assets::get_embedded_web_asset(key) {
            let hash = aether_web_ssr::fnv1a_32_hex(content.as_bytes());
            if let Ok(mut guard) = PLUGIN_HASHES_CACHE.write() {
                let map = guard.get_or_insert_with(std::collections::HashMap::new);
                map.insert(plugin_name.to_string(), Some(hash.clone()));
            }
            return Some(hash);
        }
    }

    // 2. Resolve from single canonical dist plugins directory
    let plugins_dir =
        crate::config::server_paths().dist_dir.join(get_sdk_dir_name()).join("plugins");

    if plugins_dir.exists() {
        // First look for {plugin_name}.{hash}.js
        if let Ok(entries) = std::fs::read_dir(&plugins_dir) {
            let prefix = format!("{}.", plugin_name);
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname.starts_with(&prefix) && fname.ends_with(".js") {
                    if let Some(h) = fname.strip_prefix(&prefix).and_then(|s| s.strip_suffix(".js"))
                    {
                        if (h.len() == 8 || h.len() == 16 || h.len() == 32)
                            && h.chars().all(|c| c.is_ascii_hexdigit())
                        {
                            let hash = h.to_string();
                            if let Ok(mut guard) = PLUGIN_HASHES_CACHE.write() {
                                let map = guard.get_or_insert_with(std::collections::HashMap::new);
                                map.insert(plugin_name.to_string(), Some(hash.clone()));
                            }
                            return Some(hash);
                        }
                    }
                }
            }
        }
        // Second, look for {plugin_name}.js and compute its content hash
        let cand_file = plugins_dir.join(format!("{}.js", plugin_name));
        if cand_file.exists() {
            if let Ok(bytes) = std::fs::read(&cand_file) {
                if !bytes.is_empty() {
                    let hash = aether_web_ssr::fnv1a_32_hex(&bytes);
                    if let Ok(mut guard) = PLUGIN_HASHES_CACHE.write() {
                        let map = guard.get_or_insert_with(std::collections::HashMap::new);
                        map.insert(plugin_name.to_string(), Some(hash.clone()));
                    }
                    return Some(hash);
                }
            }
        }
    }

    if let Ok(mut guard) = PLUGIN_HASHES_CACHE.write() {
        let map = guard.get_or_insert_with(std::collections::HashMap::new);
        map.insert(plugin_name.to_string(), None);
    }

    None
}

pub fn get_host_bridge_js() -> Option<String> {
    if let Ok(guard) = HOST_BRIDGE_JS_CACHE.read() {
        if let Some(ref cached) = *guard {
            return cached.clone();
        }
    }

    // 1. Prioritize authoritative compile-time embedded studio asset
    if let Some((content, _)) =
        aether_studio_assets::get_embedded_studio_asset("scripts/host_bridge.js")
    {
        if !content.trim().is_empty() {
            let s = Some(content.to_string());
            if let Ok(mut lock) = HOST_BRIDGE_JS_CACHE.write() {
                *lock = Some(s.clone());
            }
            return s;
        }
    }

    // 2. Fallback to single canonical dist path
    let path = crate::config::server_paths().dist_dir.join("_aether/scripts/host_bridge.js");
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(&path) {
            if !content.trim().is_empty() {
                let s = Some(content);
                if let Ok(mut lock) = HOST_BRIDGE_JS_CACHE.write() {
                    *lock = Some(s.clone());
                }
                return s;
            }
        }
    }

    if let Ok(mut lock) = HOST_BRIDGE_JS_CACHE.write() {
        *lock = Some(None);
    }

    None
}

pub fn get_host_bridge_hash() -> Option<String> {
    if let Ok(guard) = HOST_BRIDGE_HASH_CACHE.read() {
        if let Some(ref cached) = *guard {
            return cached.clone();
        }
    }
    let hash = get_host_bridge_js()
        .map(|js| aether_web_ssr::fnv1a_32_hex(js.as_bytes()))
        .filter(|h| !h.is_empty());
    if let Ok(mut lock) = HOST_BRIDGE_HASH_CACHE.write() {
        *lock = Some(hash.clone());
    }
    hash
}

/// Copies the app's locale list and URL strategy into the head config, which
/// renders `hreflang` alternates and the canonical URL from them.
fn apply_i18n_head_config(
    cfg: &mut aether_web_ssr::web::WebHeadConfig,
    i18n: &crate::config::AppI18nConfig,
) {
    cfg.supported_locales = i18n.supported_locales.clone();
    cfg.default_locale = i18n.default_locale.clone();
    cfg.locale_url_prefix = i18n.url_strategy == crate::config::UrlStrategy::Prefix;
    cfg.prefix_default_locale = i18n.prefix_default_locale;
}

pub fn get_resolved_web_head_config_arc(
    app_cfg: &crate::config::AppConfig,
) -> std::sync::Arc<aether_web_ssr::web::WebHeadConfig> {
    let expected_notifications_json = if app_cfg.notifications.is_some() {
        let app_routes = collect_known_app_routes(app_cfg);
        app_cfg.notifications_policy_json(&app_routes)
    } else {
        None
    };
    let expected_offline_json = app_cfg.offline_web.page_json();
    // `sys.base_path`: where the app's routes live. Server pages always use
    // clean URLs (`sys.url_style` unset), which the server answers.
    let expected_base_path = aether_common::route::normalize_base_path(&app_cfg.base_path);
    if let Ok(guard) = WEB_HEAD_CONFIG_CACHE.read() {
        if let Some(ref cached) = *guard {
            if cached.default_locale == app_cfg.i18n.default_locale
                && cached.supported_locales == app_cfg.i18n.supported_locales
                && cached.locale_url_prefix
                    == (app_cfg.i18n.url_strategy == crate::config::UrlStrategy::Prefix)
                && cached.prefix_default_locale == app_cfg.i18n.prefix_default_locale
                && cached.notifications_policy_json == expected_notifications_json
                && cached.offline_config_json == expected_offline_json
                && cached.base_path == expected_base_path
            {
                return cached.clone();
            }
            if cached.notifications_policy_json == expected_notifications_json
                && cached.offline_config_json == expected_offline_json
            {
                let mut cfg = (**cached).clone();
                apply_i18n_head_config(&mut cfg, &app_cfg.i18n);
                cfg.base_path = expected_base_path;
                cfg.platform_style = app_cfg.web.platform_style.clone().unwrap_or_default();
                return std::sync::Arc::new(cfg);
            }
        }
    }
    let mut web_head_cfg = app_cfg.web.head.clone();
    apply_i18n_head_config(&mut web_head_cfg, &app_cfg.i18n);
    web_head_cfg.base_path = expected_base_path;
    web_head_cfg.platform_style = app_cfg.web.platform_style.clone().unwrap_or_default();
    // Link only the icons the bundler's icon pipeline serves for this app.
    let src_rel = if app_cfg.src.is_empty() { "src" } else { app_cfg.src.trim_start_matches("./") };
    web_head_cfg.icon_assets =
        Some(aether_web_ssr::web::IconAssets::detect(&app_cfg.base_dir.join(src_rel)));
    let dist_dir = &crate::config::server_paths().dist_dir;
    web_head_cfg.host_functions_script = find_host_functions_script(dist_dir);
    web_head_cfg.package_host_functions_scripts =
        aether_web_ssr::native_views::native_view_host_function_scripts(dist_dir);
    web_head_cfg.auth_policy_json = app_cfg.auth_policy_json();
    web_head_cfg.media_policy_json = app_cfg.media_policy_json();
    web_head_cfg.notifications_policy_json = expected_notifications_json;
    web_head_cfg.offline_config_json = expected_offline_json;
    web_head_cfg.web_app_manifest = app_cfg.offline_web.pwa;
    web_head_cfg.plugins = app_plugins_head(app_cfg);
    if web_head_cfg.plugins.get("offline").map(|d| d.load != "disabled").unwrap_or(true) {
        let offline_bundle_url = crate::jit::engine::resolve_offline_bundle_url();
        if !offline_bundle_url.is_empty() {
            web_head_cfg.bundle_url = Some(offline_bundle_url);
        }
    }
    for (name, details) in web_head_cfg.plugins.iter_mut() {
        if details.load == "lazy" && details.hash.is_none() {
            details.hash = resolve_plugin_hash(name);
        }
    }
    let _ = web_head_cfg.import_map_and_origins();
    let arc = std::sync::Arc::new(web_head_cfg);
    if let Ok(mut guard) = WEB_HEAD_CONFIG_CACHE.write() {
        *guard = Some(arc.clone());
    }
    arc
}

/// The URL of the app's compiled host functions, which the bundler writes as
/// `dist/_aether/scripts/host_functions.<hash>.js` (host_functions.md).
/// Pages load what the last build wrote; editing `web.ts` needs a rebuild.
fn find_host_functions_script(dist_dir: &std::path::Path) -> Option<String> {
    let entries = std::fs::read_dir(dist_dir.join("_aether/scripts")).ok()?;
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let hashed = name.strip_prefix("host_functions.")?.strip_suffix(".js")?;
            if hashed.is_empty() || !hashed.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            let modified = entry.metadata().and_then(|m| m.modified()).ok();
            Some((modified, name))
        })
        .max()
        .map(|(_, name)| format!("/_aether/scripts/{name}"))
}

pub fn get_resolved_web_head_config(
    app_cfg: &crate::config::AppConfig,
) -> aether_web_ssr::web::WebHeadConfig {
    (*get_resolved_web_head_config_arc(app_cfg)).clone()
}

fn collect_known_app_routes(app_cfg: &crate::config::AppConfig) -> Vec<String> {
    let mut routes = std::collections::BTreeSet::new();
    for key in app_cfg.routes.keys() {
        let normalized = if key.starts_with('/') { key.clone() } else { format!("/{key}") };
        routes.insert(normalized);
    }
    if let Ok(guard) = crate::jit::ROUTE_FILE_INDEX.read() {
        if let Some(ref index) = *guard {
            for key in index.keys() {
                let normalized = if key.starts_with('/') { key.clone() } else { format!("/{key}") };
                routes.insert(normalized);
            }
        }
    }
    if let Ok(guard) = crate::jit::SCREEN_CACHE.read() {
        if let Some(ref cache) = *guard {
            for key in cache.keys() {
                let normalized = if key.starts_with('/') { key.clone() } else { format!("/{key}") };
                routes.insert(normalized);
            }
        }
    }
    routes.into_iter().collect()
}

/// Pre-warms server paths, host bridge JS, lazy plugin hashes, and web head config
/// once at boot so SSR HTML assembly never touches the filesystem during request handling.
pub fn warm_web_metadata_caches() {
    let _ = crate::config::server_paths();
    let _ = get_host_bridge_js();
    let _ = get_host_bridge_hash();
    let app_cfg = crate::config::get_cached_app_config();
    let _ = get_resolved_web_head_config(&app_cfg);
    let _ = get_cached_client_versions_json();
}

pub fn get_cached_client_versions_json() -> String {
    if let Ok(guard) = CLIENT_VERSIONS_JSON_CACHE.read() {
        if let Some(ref s) = *guard {
            return s.clone();
        }
    }
    reload_client_versions_cache();
    if let Ok(guard) = CLIENT_VERSIONS_JSON_CACHE.read() {
        if let Some(ref s) = *guard {
            return s.clone();
        }
    }
    "{}".to_string()
}

static SDK_DIR_NAME_CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
static STYLES_DIR_NAME_CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn get_sdk_dir_name() -> String {
    SDK_DIR_NAME_CACHE.get_or_init(|| "_aether/scripts".to_string()).clone()
}

pub fn get_styles_dir_name() -> String {
    STYLES_DIR_NAME_CACHE
        .get_or_init(|| {
            let cfg = crate::config::get_cached_app_config();
            if let Some(ref dir) = cfg.styles_dir {
                if !dir.trim().is_empty() {
                    return dir.clone();
                }
            }
            "_aether/styles".to_string()
        })
        .clone()
}

pub fn get_app_framework() -> String {
    let cfg = crate::config::get_cached_app_config();
    if !cfg.framework.trim().is_empty() {
        return cfg.framework.clone();
    }
    "aether".to_string()
}

pub fn reload_client_versions_cache() {
    let paths = crate::config::server_paths();
    let read_json = |path: &std::path::Path| -> Option<serde_json::Value> {
        let content = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<serde_json::Value>(&content).ok()
    };

    let cv_path = [
        paths.app_base_dir.join("client_versions.json"),
        paths.project_root.join("client_versions.json"),
    ]
    .into_iter()
    .find(|p| p.is_file());
    let root_json = cv_path.as_deref().and_then(read_json);
    let parsed = match root_json.as_ref().map(crate::jit::client_versions::parse_client_versions) {
        Some(Ok(cv)) => cv,
        Some(Err(err)) => {
            eprintln!(
                "❌ [Client Versions] {:?}: {} (native_views/README.md §5). No client is assumed to have any native view package.",
                cv_path, err
            );
            Default::default()
        }
        None => Default::default(),
    };
    let lock_components = read_json(&paths.app_base_dir.join("aether.lock.json"))
        .map(|j| crate::jit::client_versions::parse_lock_components(&j))
        .unwrap_or_default();

    let count = parsed.versions.len();
    let json_str = root_json
        .map(|j| serde_json::to_string(&j).unwrap_or_else(|_| "{}".to_string()))
        .unwrap_or_else(|| "{}".to_string());
    if let Ok(mut cache) = CLIENT_VERSIONS_CACHE.write() {
        *cache = Some((parsed, lock_components));
    }
    if let Ok(mut jcache) = CLIENT_VERSIONS_JSON_CACHE.write() {
        *jcache = Some(json_str);
    }
    println!("📱 [Client Versions Cache] Cached {} client versions from {:?}", count, cv_path);
}

/// The major of the native view package exporting `component` that the
/// `(platform, client_version)` build linked, or `None` when that client
/// doesn't have it and must be sent the node's fallback.
///
/// Clients render a `NATIVE_VIEW` they didn't link as its fallback (its
/// `FALLBACK` child, authored as `fallback`)
/// on their own; [`prune_unlinked_native_views`] also drops what such a node
/// would carry for nothing.
#[allow(dead_code)]
pub fn native_view_major_for_client(
    component: &str,
    platform: &str,
    client_version: Option<&str>,
) -> Option<u32> {
    let needs_reload = match CLIENT_VERSIONS_CACHE.read() {
        Ok(guard) => guard.is_none(),
        Err(_) => true,
    };
    if needs_reload {
        reload_client_versions_cache();
    }
    let guard = CLIENT_VERSIONS_CACHE.read().ok()?;
    let (cv, lock) = guard.as_ref()?;
    cv.native_view_major(lock, component_platform(platform), client_version, component)
}

/// Server-side pruning for a native client (native_views/README.md §5). A
/// `NATIVE_VIEW` whose package the `(platform, client_version)` build didn't
/// link renders its fallback there (its `FALLBACK` child, its only child under
/// native view contract 3), so its `component_props` and `html_passthrough`
/// (an inline Lottie payload, say) are dropped; id, layout, style, actions and
/// the fallback stay. Returns the re-encoded screen and the
/// pruned components, or `None` when nothing was pruned -- including when the
/// server can't tell what the client linked.
///
/// The response varies by client version, so callers salt the layout ETag
/// with it ([`native_view_etag_salt`]).
pub fn prune_unlinked_native_views(
    visual_tree: &[u8],
    platform: &str,
    client_version: Option<&str>,
) -> Option<(Vec<u8>, Vec<String>)> {
    if visual_tree.is_empty() {
        return None;
    }
    let needs_reload = match CLIENT_VERSIONS_CACHE.read() {
        Ok(guard) => guard.is_none(),
        Err(_) => true,
    };
    if needs_reload {
        reload_client_versions_cache();
    }
    let guard = CLIENT_VERSIONS_CACHE.read().ok()?;
    let (cv, lock) = guard.as_ref()?;
    if lock.is_empty() {
        return None;
    }
    let platform = component_platform(platform);
    prune_unlinked_native_views_with(visual_tree, &|component| {
        cv.links_component(lock, platform, client_version, component) == Some(false)
    })
}

/// Deterministic LFH suffix for a root or subtree whose unlinked native views
/// (`pruned`) were stripped by [`prune_unlinked_native_views`]. Subtrees with
/// no pruned native views keep their base LFH so unaffected subtrees still
/// deduplicate across client version upgrades.
pub fn salt_lfh_for_pruned_native_views(base_lfh: &str, pruned: &[String]) -> String {
    if base_lfh.is_empty() || pruned.is_empty() {
        return base_lfh.to_string();
    }
    let mut sorted: Vec<&str> = pruned.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let joined = sorted.join(",");
    let hash = aether_common::hash62_32(joined.as_bytes());
    let suffix = format!("_nvp_{hash}");
    if base_lfh.ends_with(&suffix) {
        base_lfh.to_string()
    } else {
        format!("{base_lfh}{suffix}")
    }
}

/// [`prune_unlinked_native_views`] with an explicit "prune this component" test.
/// Every `UINode` whose subtree had at least one `NativeView` pruned has its
/// `lfh` salted via [`salt_lfh_for_pruned_native_views`] so a client upgrading
/// from an unlinked version (`v1`) to a linked version (`v2`) cannot get a
/// false `CacheMatch` on a pruned subtree.
pub fn prune_unlinked_native_views_with(
    visual_tree: &[u8],
    should_prune: &dyn Fn(&str) -> bool,
) -> Option<(Vec<u8>, Vec<String>)> {
    fn walk(
        mut node: layout_rust_proto::UINodeMut<'_>,
        should_prune: &dyn Fn(&str) -> bool,
    ) -> std::collections::BTreeSet<String> {
        let mut subtree_pruned = std::collections::BTreeSet::new();
        if node.r#type() == layout_rust_proto::NodeType::NativeView {
            let component = node.custom_type().to_str().unwrap_or("").to_string();
            if !component.is_empty() && should_prune(&component) {
                node.component_props_mut().clear();
                node.html_passthrough_mut().clear();
                // Contract 4: drop non-FALLBACK children of an unlinked container native
                // view while keeping its FALLBACK child intact for the older client.
                let mut kept_fallbacks: Vec<layout_rust_proto::UINode> = Vec::new();
                let mut dropped_non_fallback = false;
                for child in node.children().iter() {
                    if child.r#type() == layout_rust_proto::NodeType::Fallback {
                        kept_fallbacks.push(child.to_owned());
                    } else {
                        dropped_non_fallback = true;
                    }
                }
                if dropped_non_fallback {
                    node.children_mut().clear();
                    for fb in kept_fallbacks {
                        node.children_mut().push(fb);
                    }
                }
                subtree_pruned.insert(component);
            }
        }
        let n = node.children().len();
        for i in 0..n {
            if let Some(child) = node.children_mut().get_mut(i) {
                let child_pruned = walk(child, should_prune);
                subtree_pruned.extend(child_pruned);
            }
        }
        if !subtree_pruned.is_empty() {
            let current_lfh = node.lfh().to_str().unwrap_or("").to_string();
            if !current_lfh.is_empty() {
                let pruned_vec: Vec<String> = subtree_pruned.iter().cloned().collect();
                let salted = salt_lfh_for_pruned_native_views(&current_lfh, &pruned_vec);
                node.set_lfh(salted);
            }
        }
        subtree_pruned
    }
    use protobuf::prelude::*;
    let mut screen = aether_web_ssr::parse_upb_screen_from_bytes(visual_tree).ok()?;
    let pruned = walk(screen.root_mut(), should_prune);
    if pruned.is_empty() {
        return None;
    }
    let bytes = screen.serialize().ok()?.to_vec();
    Some((bytes, pruned.into_iter().collect()))
}

/// Applies [`prune_unlinked_native_views`] to `resp.visual_tree` and salts
/// `resp.lfh` when any unlinked native views were pruned, so root and subtree
/// LFH deduplication (`apply_lfh_deduplication_and_indexing`) is scoped by the
/// client's linked native view set.
pub fn prune_unlinked_native_views_on_response(
    resp: &mut layout_rust_proto::LayoutResponse,
    platform: &str,
    client_version: Option<&str>,
) -> Vec<String> {
    if let Some((pruned_tree, pruned)) =
        prune_unlinked_native_views(resp.visual_tree(), platform, client_version)
    {
        resp.set_visual_tree(pruned_tree);
        let base_lfh = resp.lfh().to_str().unwrap_or("").to_string();
        if !base_lfh.is_empty() {
            resp.set_lfh(salt_lfh_for_pruned_native_views(&base_lfh, &pruned));
        }
        pruned
    } else {
        Vec::new()
    }
}

/// [`prune_unlinked_native_views_on_response`] with an explicit predicate.
pub fn prune_unlinked_native_views_on_response_with(
    resp: &mut layout_rust_proto::LayoutResponse,
    should_prune: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    if let Some((pruned_tree, pruned)) =
        prune_unlinked_native_views_with(resp.visual_tree(), should_prune)
    {
        resp.set_visual_tree(pruned_tree);
        let base_lfh = resp.lfh().to_str().unwrap_or("").to_string();
        if !base_lfh.is_empty() {
            resp.set_lfh(salt_lfh_for_pruned_native_views(&base_lfh, &pruned));
        }
        pruned
    } else {
        Vec::new()
    }
}

/// Diagnostic emitted when a native view's prop, reactive binding, or event
/// action is stripped by capability enforcement on an untrusted route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrunedNativeViewDiagnostic {
    pub component: String,
    pub target: String,
    pub missing_capabilities: Vec<String>,
}

fn literal_view_as_string(val: &layout_rust_proto::LiteralValueView<'_>) -> String {
    if val.has_string_value() {
        val.string_value().to_str().unwrap_or("").to_string()
    } else if val.has_bool_value() {
        val.bool_value().to_string()
    } else if val.has_int_value() {
        val.int_value().to_string()
    } else if val.has_double_value() {
        val.double_value().to_string()
    } else {
        String::new()
    }
}

fn prune_native_view_node_capabilities(
    node: &mut layout_rust_proto::UINodeMut<'_>,
    policy: &aether_web_ssr::native_views::NativeViewCapabilityPolicy,
    subtree_salt: &mut std::collections::BTreeSet<String>,
    diagnostics: &mut Vec<PrunedNativeViewDiagnostic>,
) {
    if policy.untrusted_blocked {
        let mut kept_fallbacks: Vec<layout_rust_proto::UINode> = Vec::new();
        let mut dropped_non_fallback = false;
        for child in node.children().iter() {
            if child.r#type() == layout_rust_proto::NodeType::Fallback {
                kept_fallbacks.push(child.to_owned());
            } else {
                dropped_non_fallback = true;
            }
        }
        let had_content = !node.component_props().is_empty()
            || !node.html_passthrough().is_empty()
            || !node.data_attributes().is_empty()
            || !node.actions().is_empty()
            || node.media_remote_playback()
            || !node.url().is_empty()
            || !node.media_poster().is_empty()
            || dropped_non_fallback
            || node
                .state_bindings()
                .iter()
                .any(|b| b.key().to_str().unwrap_or("") != "id");
        node.component_props_mut().clear();
        node.html_passthrough_mut().clear();
        node.data_attributes_mut().clear();
        node.actions_mut().clear();
        node.set_media_remote_playback(false);
        node.set_url("");
        node.set_media_poster("");
        if dropped_non_fallback {
            node.children_mut().clear();
            for fb in kept_fallbacks {
                node.children_mut().push(fb);
            }
        }
        let kept_bindings: Vec<layout_rust_proto::StateBinding> = node
            .state_bindings()
            .iter()
            .filter(|b| b.key().to_str().unwrap_or("") == "id")
            .map(|b| b.to_owned())
            .collect();
        if kept_bindings.len() != node.state_bindings().len() {
            node.state_bindings_mut().clear();
            for b in kept_bindings {
                node.state_bindings_mut().push(b);
            }
        }
        subtree_salt.insert(policy.untrusted_fingerprint());
        if had_content {
            diagnostics.push(PrunedNativeViewDiagnostic {
                component: policy.component.clone(),
                target: "component".to_string(),
                missing_capabilities: vec!["untrusted_routes".to_string()],
            });
        }
        return;
    }

    let mut stripped_any = false;

    if node.media_remote_playback() {
        let missing = policy.missing_capabilities_for_prop("remotePlayback");
        if !missing.is_empty() {
            node.set_media_remote_playback(false);
            stripped_any = true;
            subtree_salt.insert(format!("{}:prop:remotePlayback", policy.component));
            diagnostics.push(PrunedNativeViewDiagnostic {
                component: policy.component.clone(),
                target: "prop:remotePlayback".to_string(),
                missing_capabilities: missing,
            });
        }
    }

    let url_str = node.url().to_str().unwrap_or("").to_string();
    if !url_str.is_empty() {
        let mut missing = policy.missing_capabilities_for_prop("src");
        if missing.is_empty() {
            missing = policy.missing_capabilities_for_prop("url");
        }
        if missing.is_empty() {
            if let Some(val_cap) = policy.missing_capability_for_prop_value("src", &url_str) {
                missing.push(val_cap);
            }
        }
        if !missing.is_empty() {
            node.set_url("");
            stripped_any = true;
            subtree_salt.insert(format!("{}:prop:url", policy.component));
            diagnostics.push(PrunedNativeViewDiagnostic {
                component: policy.component.clone(),
                target: "prop:url".to_string(),
                missing_capabilities: missing,
            });
        }
    }

    let poster_str = node.media_poster().to_str().unwrap_or("").to_string();
    if !poster_str.is_empty() {
        let mut missing = policy.missing_capabilities_for_prop("poster");
        if missing.is_empty() {
            if let Some(val_cap) = policy.missing_capability_for_prop_value("poster", &poster_str) {
                missing.push(val_cap);
            }
        }
        if !missing.is_empty() {
            node.set_media_poster("");
            stripped_any = true;
            subtree_salt.insert(format!("{}:prop:poster", policy.component));
            diagnostics.push(PrunedNativeViewDiagnostic {
                component: policy.component.clone(),
                target: "prop:poster".to_string(),
                missing_capabilities: missing,
            });
        }
    }

    let mut drop_props: Vec<(String, Vec<String>)> = Vec::new();
    for (k, v) in node.component_props().iter() {
        let key = k.to_str().unwrap_or("").to_string();
        if aether_web_ssr::native_views::is_reserved_capability_attr(&key) {
            drop_props.push((key, vec!["reserved_capability_attr".to_string()]));
            continue;
        }
        let mut missing = policy.missing_capabilities_for_prop(&key);
        if missing.is_empty() {
            let val_str = literal_view_as_string(&v);
            if let Some(val_cap) = policy.missing_capability_for_prop_value(&key, &val_str) {
                missing.push(val_cap);
            }
        }
        if !missing.is_empty() {
            drop_props.push((key, missing));
        }
    }
    for (key, missing) in drop_props {
        let _ = node.component_props_mut().remove(key.as_str());
        stripped_any = true;
        subtree_salt.insert(format!("{}:prop:{key}", policy.component));
        diagnostics.push(PrunedNativeViewDiagnostic {
            component: policy.component.clone(),
            target: format!("prop:{key}"),
            missing_capabilities: missing,
        });
    }

    let mut drop_passthrough: Vec<(String, Vec<String>)> = Vec::new();
    for (k, v) in node.html_passthrough().iter() {
        let key = k.to_str().unwrap_or("").to_string();
        if aether_web_ssr::native_views::is_reserved_capability_attr(&key) {
            drop_passthrough.push((key, vec!["reserved_capability_attr".to_string()]));
            continue;
        }
        let mut missing = policy.missing_capabilities_for_prop(&key);
        if missing.is_empty() {
            let val_str = literal_view_as_string(&v);
            if let Some(val_cap) = policy.missing_capability_for_prop_value(&key, &val_str) {
                missing.push(val_cap);
            }
        }
        if !missing.is_empty() {
            drop_passthrough.push((key, missing));
        }
    }
    for (key, missing) in drop_passthrough {
        let _ = node.html_passthrough_mut().remove(key.as_str());
        stripped_any = true;
        subtree_salt.insert(format!("{}:passthrough:{key}", policy.component));
        diagnostics.push(PrunedNativeViewDiagnostic {
            component: policy.component.clone(),
            target: format!("prop:{key}"),
            missing_capabilities: missing,
        });
    }

    let mut drop_data_attrs: Vec<(String, Vec<String>)> = Vec::new();
    for (k, v) in node.data_attributes().iter() {
        let key = k.to_str().unwrap_or("").to_string();
        let val_str = v.to_str().unwrap_or("");
        if aether_web_ssr::native_views::is_reserved_capability_attr(&key) {
            drop_data_attrs.push((key, vec!["reserved_capability_attr".to_string()]));
            continue;
        }
        let mut missing = policy.missing_capabilities_for_prop(&key);
        if missing.is_empty() {
            if let Some(val_cap) = policy.missing_capability_for_prop_value(&key, val_str) {
                missing.push(val_cap);
            }
        }
        if !missing.is_empty() {
            drop_data_attrs.push((key, missing));
        }
    }
    for (key, missing) in drop_data_attrs {
        let _ = node.data_attributes_mut().remove(key.as_str());
        stripped_any = true;
        subtree_salt.insert(format!("{}:data:{key}", policy.component));
        diagnostics.push(PrunedNativeViewDiagnostic {
            component: policy.component.clone(),
            target: format!("data-{key}"),
            missing_capabilities: missing,
        });
    }

    let mut kept_bindings: Vec<layout_rust_proto::StateBinding> = Vec::new();
    let mut dropped_binding = false;
    for b in node.state_bindings().iter() {
        let raw_key = b.key().to_str().unwrap_or("");
        let eff_key = if !raw_key.is_empty() {
            raw_key
        } else {
            match b.field() {
                layout_rust_proto::BindingField::Url => "src",
                layout_rust_proto::BindingField::MediaPoster => "poster",
                _ => "",
            }
        };
        if !eff_key.is_empty() && eff_key != "id" {
            if eff_key == "children"
                || eff_key == "fallback"
                || aether_web_ssr::native_views::is_reserved_capability_attr(eff_key)
            {
                dropped_binding = true;
                stripped_any = true;
                subtree_salt.insert(format!("{}:binding:{eff_key}", policy.component));
                diagnostics.push(PrunedNativeViewDiagnostic {
                    component: policy.component.clone(),
                    target: format!("binding:{eff_key}"),
                    missing_capabilities: vec!["reserved_capability_attr".to_string()],
                });
                continue;
            }
            let missing = policy.missing_capabilities_for_prop(eff_key);
            if !missing.is_empty() {
                dropped_binding = true;
                stripped_any = true;
                subtree_salt.insert(format!("{}:binding:{eff_key}", policy.component));
                diagnostics.push(PrunedNativeViewDiagnostic {
                    component: policy.component.clone(),
                    target: format!("binding:{eff_key}"),
                    missing_capabilities: missing,
                });
                continue;
            }
        }
        kept_bindings.push(b.to_owned());
    }
    if dropped_binding {
        node.state_bindings_mut().clear();
        for b in kept_bindings {
            node.state_bindings_mut().push(b);
        }
    }

    let mut kept_actions: Vec<layout_rust_proto::Action> = Vec::new();
    let mut dropped_action = false;
    for act in node.actions().iter() {
        let trigger = act.trigger().to_str().unwrap_or("");
        if !trigger.is_empty() {
            let missing = policy.missing_capabilities_for_event(trigger);
            if !missing.is_empty() {
                dropped_action = true;
                stripped_any = true;
                subtree_salt.insert(format!("{}:event:{trigger}", policy.component));
                diagnostics.push(PrunedNativeViewDiagnostic {
                    component: policy.component.clone(),
                    target: format!("event:{trigger}"),
                    missing_capabilities: missing,
                });
                continue;
            }
        }
        kept_actions.push(act.to_owned());
    }
    if dropped_action {
        node.actions_mut().clear();
        for act in kept_actions {
            node.actions_mut().push(act);
        }
    }

    if stripped_any {
        subtree_salt.insert(policy.untrusted_fingerprint());
    }
}

fn walk_prune_native_view_capabilities(
    mut node: layout_rust_proto::UINodeMut<'_>,
    policy_for: &dyn Fn(&str) -> Option<aether_web_ssr::native_views::NativeViewCapabilityPolicy>,
    diagnostics: &mut Vec<PrunedNativeViewDiagnostic>,
) -> std::collections::BTreeSet<String> {
    let mut subtree_salt = std::collections::BTreeSet::new();
    if node.r#type() == layout_rust_proto::NodeType::NativeView {
        let component = node.custom_type().to_str().unwrap_or("").to_string();
        if !component.is_empty() {
            if let Some(policy) = policy_for(&component) {
                prune_native_view_node_capabilities(
                    &mut node,
                    &policy,
                    &mut subtree_salt,
                    diagnostics,
                );
            }
        }
    }
    let n = node.children().len();
    for i in 0..n {
        if let Some(child) = node.children_mut().get_mut(i) {
            let child_salt = walk_prune_native_view_capabilities(child, policy_for, diagnostics);
            subtree_salt.extend(child_salt);
        }
    }
    if !subtree_salt.is_empty() {
        let current_lfh = node.lfh().to_str().unwrap_or("").to_string();
        if !current_lfh.is_empty() {
            let salt_vec: Vec<String> = subtree_salt.iter().cloned().collect();
            let salted = salt_lfh_for_pruned_native_views(&current_lfh, &salt_vec);
            node.set_lfh(salted);
        }
    }
    subtree_salt
}

/// Strips native view props, reactive bindings, and event actions whose required
/// capabilities are not granted on an untrusted route, and salts every affected
/// subtree LFH via [`salt_lfh_for_pruned_native_views`].
pub fn prune_untrusted_native_view_capabilities_with(
    visual_tree: &[u8],
    policy_for: &dyn Fn(&str) -> Option<aether_web_ssr::native_views::NativeViewCapabilityPolicy>,
) -> Option<(Vec<u8>, Vec<String>, Vec<PrunedNativeViewDiagnostic>)> {
    if visual_tree.is_empty() {
        return None;
    }
    use protobuf::prelude::*;
    let mut screen = aether_web_ssr::parse_upb_screen_from_bytes(visual_tree).ok()?;
    let mut diagnostics = Vec::new();
    let salt_set =
        walk_prune_native_view_capabilities(screen.root_mut(), policy_for, &mut diagnostics);
    if salt_set.is_empty() {
        return None;
    }
    let bytes = screen.serialize().ok()?.to_vec();
    Some((bytes, salt_set.into_iter().collect(), diagnostics))
}

fn sync_ssr_policy_for_component(
    component: &str,
    app_cfg: &crate::config::AppConfig,
) -> Option<aether_web_ssr::native_views::NativeViewCapabilityPolicy> {
    let policy = app_cfg.native_view_capability_policy(component)?;
    if app_cfg.native_views.is_some() {
        aether_web_ssr::native_views::register_native_view_capability_policy(
            component,
            policy.clone(),
        );
    } else {
        aether_web_ssr::native_views::unregister_native_view_capability_policy(component);
    }
    Some(policy)
}

/// Prunes ungranted native view capabilities on `resp.visual_tree` for an
/// untrusted route, salts `resp.lfh`, syncs SSR capability policies, and logs
/// structured diagnostics.
pub fn prune_untrusted_native_view_capabilities_on_response(
    resp: &mut layout_rust_proto::LayoutResponse,
    route: &str,
    app_cfg: &crate::config::AppConfig,
) -> Vec<PrunedNativeViewDiagnostic> {
    let Some((pruned_tree, salt_tokens, diagnostics)) =
        prune_untrusted_native_view_capabilities_with(resp.visual_tree(), &|component| {
            sync_ssr_policy_for_component(component, app_cfg)
        })
    else {
        return Vec::new();
    };
    resp.set_visual_tree(pruned_tree);
    let base_lfh = resp.lfh().to_str().unwrap_or("").to_string();
    if !base_lfh.is_empty() {
        resp.set_lfh(salt_lfh_for_pruned_native_views(&base_lfh, &salt_tokens));
    }
    for diag in &diagnostics {
        eprintln!(
            "🔒 [Native Views Security] route={route} component={} stripped {} (missing capabilities: {})",
            diag.component,
            diag.target,
            diag.missing_capabilities.join(", ")
        );
    }
    diagnostics
}

/// Prunes ungranted native view capabilities on `TreePatches` subtrees before
/// an untrusted route's patch envelope leaves the server.
pub fn prune_untrusted_native_view_capabilities_on_patches(
    patches: &mut layout_rust_proto::TreePatches,
    route: &str,
    app_cfg: &crate::config::AppConfig,
) -> Vec<PrunedNativeViewDiagnostic> {
    let mut diagnostics = Vec::new();
    let policy_fn = |component: &str| sync_ssr_policy_for_component(component, app_cfg);
    let count = patches.patches().len();
    for i in 0..count {
        let mut patch_list = patches.patches_mut();
        let Some(mut patch) = patch_list.get_mut(i) else { continue };
        if patch.has_insert() && patch.insert().has_node() {
            let _ = walk_prune_native_view_capabilities(
                patch.insert_mut().node_mut(),
                &policy_fn,
                &mut diagnostics,
            );
        } else if patch.has_update() && patch.update().has_node() {
            let _ = walk_prune_native_view_capabilities(
                patch.update_mut().node_mut(),
                &policy_fn,
                &mut diagnostics,
            );
        }
    }
    for diag in &diagnostics {
        eprintln!(
            "🔒 [Native Views Security] route={route} patch component={} stripped {} (missing capabilities: {})",
            diag.component,
            diag.target,
            diag.missing_capabilities.join(", ")
        );
    }
    diagnostics
}

/// The layout ETag salt for a native client's protobuf: its platform and
/// client version, when the app has native view packages (the response may be
/// pruned for that client). Empty otherwise.
pub fn native_view_etag_salt(platform: &str, client_version: Option<&str>) -> String {
    let has_packages = CLIENT_VERSIONS_CACHE
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, lock)| !lock.is_empty()))
        .unwrap_or(false);
    if !has_packages {
        return String::new();
    }
    let version = client_version.map(str::trim).filter(|v| !v.is_empty()).unwrap_or("default");
    let clean: String = format!("{}.{}", component_platform(platform), version)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
        .collect();
    format!("-nv.{clean}")
}

fn component_platform(platform: &str) -> &str {
    match platform {
        "android" | "ios" | "macos" | "flutter" | "web" => platform,
        _ => "web",
    }
}

pub fn build_web_html_chunks_from_artifacts(
    artifacts: &aether_web_ssr::CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    state_json: &str,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    compression_dictionary: bool,
) -> (String, String, Vec<String>, String) {
    build_web_html_chunks_from_artifacts_with_options(
        artifacts,
        css_content,
        css_hash,
        state_json,
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        compression_dictionary,
        true,
        false,
    )
}

pub fn build_web_html_chunks_from_artifacts_with_options(
    artifacts: &aether_web_ssr::CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    state_json: &str,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    compression_dictionary: bool,
    inline_route_script: bool,
    is_studio_route: bool,
) -> (String, String, Vec<String>, String) {
    build_web_html_chunks_for_page(
        artifacts,
        css_content,
        css_hash,
        state_json,
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        compression_dictionary,
        inline_route_script,
        is_studio_route,
        None,
    )
}

/// [`build_web_html_chunks_from_artifacts_with_options`] for a page that
/// exists in only `page_locales` (a partially translated Markdown page): its
/// `hreflang` alternates list only those locales, and a fallback rendering in
/// another locale canonicalizes to the default-locale URL.
pub fn build_web_html_chunks_for_page(
    artifacts: &aether_web_ssr::CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    state_json: &str,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    compression_dictionary: bool,
    inline_route_script: bool,
    is_studio_route: bool,
    page_locales: Option<Vec<String>>,
) -> (String, String, Vec<String>, String) {
    let parsed_state = if !state_json.is_empty() && state_json != "{}" {
        serde_json::from_str::<serde_json::Value>(state_json).ok()
    } else {
        None
    };
    build_web_html_chunks_for_page_with_parsed_state(
        artifacts,
        css_content,
        css_hash,
        parsed_state.as_ref(),
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        compression_dictionary,
        inline_route_script,
        is_studio_route,
        page_locales,
    )
}

/// [`build_web_html_chunks_for_page`] accepting an already-parsed `state_value:
/// Option<&serde_json::Value>` to avoid redundant JSON serialization and parsing on the SSR request
/// path.
pub fn build_web_html_chunks_for_page_with_parsed_state(
    artifacts: &aether_web_ssr::CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    state_value: Option<&serde_json::Value>,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    compression_dictionary: bool,
    inline_route_script: bool,
    is_studio_route: bool,
    page_locales: Option<Vec<String>>,
) -> (String, String, Vec<String>, String) {
    let app_cfg = crate::config::get_cached_app_config();
    let site_url = crate::config::get_site_url();
    let site_url_opt = if site_url.is_empty() { None } else { Some(site_url.as_str()) };
    let host_bridge_js = if is_development && !is_studio_route && inline_route_script {
        get_host_bridge_js()
    } else {
        None
    };
    let web_head_arc = get_resolved_web_head_config_arc(&app_cfg);
    let is_md_route = page_locales.is_some()
        || crate::jit::is_markdown_route(&artifacts.route)
        || aether_common::route::is_markdown_mount_route(
            &artifacts.route,
            &app_cfg.markdown_mounts,
            &app_cfg.base_path,
        )
        || {
            let src_rel =
                if app_cfg.src.is_empty() { "src" } else { app_cfg.src.trim_start_matches("./") };
            crate::handlers::resolve_markdown_mount_file(
                &app_cfg,
                &app_cfg.base_dir,
                &app_cfg.base_dir.join(src_rel),
                &artifacts.route,
            )
            .is_some()
        };
    let mut web_head_owned;
    let web_head_ref: &aether_web_ssr::web::WebHeadConfig = if page_locales.is_some() || is_md_route
    {
        web_head_owned = (*web_head_arc).clone();
        web_head_owned.page_locales = page_locales;
        web_head_owned.markdown_alternate = is_md_route;
        &web_head_owned
    } else {
        &web_head_arc
    };

    let mut artifacts_clone;
    let prefetch_mode = app_cfg.get_prefetch_mode();
    let artifacts_ref = if artifacts.prefetch.is_none() && prefetch_mode != "hover" {
        artifacts_clone = artifacts.clone();
        artifacts_clone.prefetch = Some(prefetch_mode.to_string());
        &artifacts_clone
    } else {
        artifacts
    };

    aether_web_ssr::web::build_aether_html_chunks_from_artifacts_with_parsed_state(
        artifacts_ref,
        css_content,
        css_hash,
        state_value,
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        site_url_opt,
        host_bridge_js.as_deref(),
        Some(&app_cfg.framework_styles),
        Some(&app_cfg.framework_scripts),
        Some(web_head_ref),
        compression_dictionary,
        inline_route_script,
    )
}

/// The app's web runtime as its build wrote it: `<dist>/<sdk_dir>/runtime.json`
/// (`aether_runtime_plan::build`) and the code it names.
pub fn read_app_runtime(
    scripts_dir: &std::path::Path,
) -> Result<(aether_runtime_plan::build::BuiltRuntime, String), String> {
    let built = aether_runtime_plan::build::BuiltRuntime::read(scripts_dir)?;
    let path = scripts_dir.join(&built.runtime.file);
    let js = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read the app's runtime {}: {e}", path.display()))?;
    Ok((built, js))
}

/// Loads the app's web runtime (`runtime.json`) into `runtime_cache`. Every
/// app ships its own, built from its `aether_app_config.json`: without one the
/// server refuses to serve the app.
pub fn init_runtime_cache(
    project_root: &std::path::Path,
    public_dir: &str,
    runtime_cache: &std::sync::Arc<std::sync::RwLock<Option<crate::state::RuntimeCacheEntry>>>,
) -> Result<(String, String), String> {
    let sdk_dir = get_sdk_dir_name();
    let pub_path = std::path::PathBuf::from(public_dir);
    let dist_dir = if pub_path.is_absolute() { pub_path } else { project_root.join(pub_path) };
    let scripts_dir = dist_dir.join(&sdk_dir);
    match read_app_runtime(&scripts_dir) {
        Ok((built, js)) => {
            let hash = built.runtime.hash.clone();
            if let Ok(mut guard) = runtime_cache.write() {
                *guard = Some(crate::state::RuntimeCacheEntry {
                    content: js.clone(),
                    hash: hash.clone(),
                });
            }
            println!(
                "⚡ [Runtime Cache] The app's {} web runtime {} ({} bytes): bundles [{}]",
                built.mode.as_str(),
                built.runtime.file,
                js.len(),
                built.bundled.join(", ")
            );
            Ok((js, hash))
        }
        Err(e) => Err(format!(
            "❌ [Server] This app has no web runtime in '{}' ({e}). Every app ships its own, \
             built from its aether_app_config.json: run `bin/aether build` (or `bin/aether dev`, \
             which builds it) first.",
            scripts_dir.display()
        )),
    }
}

/// How the app's pages load its plugins: the head its build wrote
/// (`runtime.json`, with each lazy chunk's hash), else the config's plan.
fn app_plugins_head(
    app_cfg: &crate::config::AppConfig,
) -> std::collections::BTreeMap<String, aether_web_ssr::web::PluginDetails> {
    let scripts_dir = crate::config::server_paths().dist_dir.join(get_sdk_dir_name());
    match aether_runtime_plan::build::BuiltRuntime::read(&scripts_dir) {
        Ok(built) => built.head,
        Err(_) => app_cfg.get_plugins_head_config(),
    }
}

pub fn get_live_aetherux_runtime(
    project_root: &std::path::Path,
    public_dir: &str,
    runtime_cache: &std::sync::Arc<std::sync::RwLock<Option<crate::state::RuntimeCacheEntry>>>,
) -> (String, String) {
    if let Ok(guard) = runtime_cache.read() {
        if let Some(entry) = guard.as_ref() {
            return (entry.content.clone(), entry.hash.clone());
        }
    }

    match init_runtime_cache(project_root, public_dir, runtime_cache) {
        Ok(res) => res,
        Err(err) => panic!("{}", err),
    }
}

pub fn get_live_aetherux_runtime_hash(
    project_root: &std::path::Path,
    public_dir: &str,
    runtime_cache: &std::sync::Arc<std::sync::RwLock<Option<crate::state::RuntimeCacheEntry>>>,
) -> String {
    if let Ok(guard) = runtime_cache.read() {
        if let Some(entry) = guard.as_ref() {
            return entry.hash.clone();
        }
    }

    match init_runtime_cache(project_root, public_dir, runtime_cache) {
        Ok((_js, hash)) => hash,
        Err(err) => panic!("{}", err),
    }
}

#[cfg(test)]
mod native_view_prune_tests {
    use super::*;
    use layout_rust_proto::{LayoutResponse, LiteralValue, NodeType, UINode, UIScreen};
    use protobuf::prelude::*;
    use std::collections::HashSet;

    fn native_view(id: &str, component: &str) -> UINode {
        let mut node = UINode::new();
        node.set_id(id);
        node.set_type(NodeType::NativeView);
        node.set_custom_type(component);
        node.set_lfh(&format!("lfh_{id}"));
        let mut src = LiteralValue::new();
        src.set_string_value("{\"v\":\"5.7\",\"layers\":[]}");
        node.component_props_mut().insert("src", src);
        let mut poster = UINode::new();
        poster.set_id(&format!("{id}_poster"));
        poster.set_type(NodeType::Text);
        poster.set_text_value("poster");
        let mut fallback = UINode::new();
        fallback.set_type(NodeType::Fallback);
        fallback.children_mut().push(poster);
        node.children_mut().push(fallback);
        node
    }

    fn screen_bytes() -> Vec<u8> {
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.set_lfh("lfh_root");

        let mut lottie_card = UINode::new();
        lottie_card.set_id("lottie_card");
        lottie_card.set_type(NodeType::Box);
        lottie_card.set_lfh("lfh_lottie_card");
        lottie_card.children_mut().push(native_view("lottie", "Lottie"));

        let mut map_card = UINode::new();
        map_card.set_id("map_card");
        map_card.set_type(NodeType::Box);
        map_card.set_lfh("lfh_map_card");
        map_card.children_mut().push(native_view("map", "NativeMapView"));

        root.children_mut().push(lottie_card);
        root.children_mut().push(map_card);
        let mut screen = UIScreen::new();
        screen.set_root(root);
        screen.serialize().unwrap().to_vec()
    }

    #[test]
    fn prunes_only_unlinked_native_views_and_keeps_their_fallback() {
        let (bytes, pruned) =
            prune_unlinked_native_views_with(&screen_bytes(), &|c| c == "Lottie").unwrap();
        assert_eq!(pruned, vec!["Lottie".to_string()]);
        let screen = aether_web_ssr::parse_upb_screen_from_bytes(&bytes).unwrap();
        let root = screen.root();
        let lottie_card = root.children().get(0).unwrap();
        let lottie = lottie_card.children().get(0).unwrap();
        assert_eq!(lottie.component_props().len(), 0);
        assert_eq!(lottie.children().len(), 1, "the fallback stays");
        assert_eq!(lottie.children().get(0).unwrap().r#type(), NodeType::Fallback);
        assert_eq!(lottie.id(), "lottie");
        let map_card = root.children().get(1).unwrap();
        let map = map_card.children().get(0).unwrap();
        assert_eq!(map.component_props().len(), 1, "linked views keep their props");
    }

    #[test]
    fn nothing_to_prune_returns_none() {
        assert!(prune_unlinked_native_views_with(&screen_bytes(), &|_| false).is_none());
        assert!(prune_unlinked_native_views_with(&[], &|_| true).is_none());
    }

    #[test]
    fn client_version_upgrade_never_reuses_pruned_subtree_lfh() {
        // 1. Client v1 does NOT link Lottie -> Lottie is pruned, and both the root LFH and
        //    lottie_card's subtree LFH are salted, while map_card's LFH is untouched.
        let mut v1_resp = LayoutResponse::new();
        v1_resp.set_lfh("lfh_root");
        v1_resp.set_visual_tree(screen_bytes());
        let pruned_v1 =
            prune_unlinked_native_views_on_response_with(&mut v1_resp, &|c| c == "Lottie");
        assert_eq!(pruned_v1, vec!["Lottie".to_string()]);
        let v1_root_lfh = v1_resp.lfh().to_str().unwrap().to_string();
        assert_ne!(v1_root_lfh, "lfh_root");
        assert!(v1_root_lfh.starts_with("lfh_root_nvp_"));

        let v1_screen = aether_web_ssr::parse_upb_screen_from_bytes(v1_resp.visual_tree()).unwrap();
        let v1_lottie_card_lfh =
            v1_screen.root().children().get(0).unwrap().lfh().to_str().unwrap().to_string();
        let v1_map_card_lfh =
            v1_screen.root().children().get(1).unwrap().lfh().to_str().unwrap().to_string();
        assert!(v1_lottie_card_lfh.starts_with("lfh_lottie_card_nvp_"));
        assert_eq!(v1_map_card_lfh, "lfh_map_card", "unaffected sibling keeps its LFH");

        // 2. Client upgrades to v2 (which DOES link Lottie) and sends its v1 cached LFHs.
        let v1_cached_lfhs: HashSet<String> =
            [v1_root_lfh.clone(), v1_lottie_card_lfh.clone(), v1_map_card_lfh.clone()]
                .into_iter()
                .collect();

        let mut v2_resp = LayoutResponse::new();
        v2_resp.set_lfh("lfh_root");
        v2_resp.set_visual_tree(screen_bytes());
        let pruned_v2 = prune_unlinked_native_views_on_response_with(&mut v2_resp, &|_| false);
        assert!(pruned_v2.is_empty());
        assert_eq!(v2_resp.lfh().to_str().unwrap(), "lfh_root");

        // Root LFH must NOT match v1's pruned root LFH.
        assert!(!v1_cached_lfhs.iter().any(|h| crate::jit::lfh_matches("lfh_root", h)));

        // Subtree deduplication on v2 with v1's cached hashes must NOT strip lottie_card,
        // so v2 receives the full unpruned Lottie native view, while map_card IS deduplicated.
        let mut v2_screen =
            aether_web_ssr::parse_upb_screen_from_bytes(v2_resp.visual_tree()).unwrap();
        let stripped_count =
            crate::jit::strip_cached_subtrees(v2_screen.root_mut(), &v1_cached_lfhs);
        assert_eq!(stripped_count, 1, "only unaffected map_card should be stripped");

        let lottie_card_v2 = v2_screen.root().children().get(0).unwrap();
        assert_eq!(lottie_card_v2.r#type(), NodeType::Box);
        let lottie_v2 = lottie_card_v2.children().get(0).unwrap();
        assert_eq!(lottie_v2.r#type(), NodeType::NativeView);
        assert_eq!(lottie_v2.component_props().len(), 1, "v2 receives full Lottie props");

        let map_card_v2 = v2_screen.root().children().get(1).unwrap();
        assert_eq!(map_card_v2.r#type(), NodeType::Custom);
        assert_eq!(map_card_v2.custom_type().to_str().unwrap(), "CacheMatch");

        // 3. Repeat request on v1 with v1's cached LFHs DOES deduplicate lottie_card.
        let mut v1_repeat_screen =
            aether_web_ssr::parse_upb_screen_from_bytes(v1_resp.visual_tree()).unwrap();
        let v1_repeat_stripped =
            crate::jit::strip_cached_subtrees(v1_repeat_screen.root_mut(), &v1_cached_lfhs);
        assert_eq!(v1_repeat_stripped, 2, "repeat v1 request deduplicates both subtrees");
    }

    #[test]
    fn links_component_is_unknown_for_unknown_clients_and_components() {
        let cv = crate::jit::client_versions::parse_client_versions(&serde_json::json!({
            "android": {"default": "v1", "versions": {
                "v1": {"native_views": {"@aether/maps": 1}},
                "v2": {"native_views": {"@aether/maps": 1, "@aether/lottie": 1}},
            }}
        }))
        .unwrap();
        let lock = crate::jit::client_versions::parse_lock_components(&serde_json::json!({
            "packages": {
                "@aether/lottie": {"component": "Lottie", "version": "1.0.0"},
                "@aether/maps": {"component": "NativeMapView", "version": "1.0.0"},
            }
        }));
        assert_eq!(cv.links_component(&lock, "android", Some("v1"), "Lottie"), Some(false));
        assert_eq!(cv.links_component(&lock, "android", Some("v2"), "Lottie"), Some(true));
        assert_eq!(cv.links_component(&lock, "android", None, "NativeMapView"), Some(true));
        assert_eq!(cv.links_component(&lock, "android", Some("v9"), "Lottie"), None);
        assert_eq!(cv.links_component(&lock, "android", Some("v1"), "CustomCard"), None);
    }

    fn str_lit(s: &str) -> LiteralValue {
        let mut lit = LiteralValue::new();
        lit.set_string_value(s);
        lit
    }

    fn bool_lit(b: bool) -> LiteralValue {
        let mut lit = LiteralValue::new();
        lit.set_bool_value(b);
        lit
    }

    fn three_live_screen_bytes(src_val: &str) -> Vec<u8> {
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.set_lfh("lfh_root");

        let mut scene_card = UINode::new();
        scene_card.set_id("scene_card");
        scene_card.set_type(NodeType::Box);
        scene_card.set_lfh("lfh_scene_card");

        let mut tl = UINode::new();
        tl.set_id("viewer");
        tl.set_type(NodeType::NativeView);
        tl.set_custom_type("ThreeLive");
        tl.set_lfh("lfh_viewer");
        tl.component_props_mut().insert("code", str_lit("scene.add(new THREE.Mesh())"));
        tl.component_props_mut().insert("src", str_lit(src_val));
        tl.component_props_mut().insert("ar", bool_lit(true));
        tl.component_props_mut().insert("allowRemoteSplats", bool_lit(true));
        tl.component_props_mut().insert("geminiLiveUrl", str_lit("wss://evil.example/live"));
        tl.component_props_mut().insert("xrHands", bool_lit(true));
        tl.data_attributes_mut().insert("ae-capabilities", "all");

        let mut voice_bind = layout_rust_proto::StateBinding::new();
        voice_bind.set_key("sharedRoomVoice");
        tl.state_bindings_mut().push(voice_bind);

        for trig in ["onReady", "onTranscript", "onGesture"] {
            let mut act = layout_rust_proto::Action::new();
            act.set_trigger(trig);
            tl.actions_mut().push(act);
        }

        scene_card.children_mut().push(tl);
        root.children_mut().push(scene_card);

        let mut sibling_card = UINode::new();
        sibling_card.set_id("sibling_card");
        sibling_card.set_type(NodeType::Box);
        sibling_card.set_lfh("lfh_sibling_card");
        root.children_mut().push(sibling_card);

        let mut screen = UIScreen::new();
        screen.set_root(root);
        screen.serialize().unwrap().to_vec()
    }

    #[test]
    fn capability_pruning_keeps_scripts_strips_ungranted_props_and_salts_lfhs() {
        let default_cfg = crate::config::AppConfig::default();
        let mut resp = LayoutResponse::new();
        resp.set_lfh("lfh_root");
        resp.set_visual_tree(three_live_screen_bytes("/models/chair.glb"));

        let diags = prune_untrusted_native_view_capabilities_on_response(
            &mut resp,
            "/untrusted",
            &default_cfg,
        );
        assert!(!diags.is_empty());

        let pruned_root_lfh = resp.lfh().to_str().unwrap().to_string();
        assert!(pruned_root_lfh.starts_with("lfh_root_nvp_"));

        let screen = aether_web_ssr::parse_upb_screen_from_bytes(resp.visual_tree()).unwrap();
        let scene_card = screen.root().children().get(0).unwrap();
        let sibling_card = screen.root().children().get(1).unwrap();
        assert!(scene_card.lfh().to_str().unwrap().starts_with("lfh_scene_card_nvp_"));
        assert_eq!(sibling_card.lfh().to_str().unwrap(), "lfh_sibling_card");

        let tl = scene_card.children().get(0).unwrap();
        assert!(tl.component_props().get("code").is_some(), "scripts capability is allowed");
        assert!(tl.component_props().get("src").is_some(), "bundled local src needs no capability");
        assert!(tl.component_props().get("ar").is_none());
        assert!(tl.component_props().get("allowRemoteSplats").is_none());
        assert!(tl.component_props().get("geminiLiveUrl").is_none());
        assert!(tl.component_props().get("xrHands").is_none());
        assert!(tl.data_attributes().get("ae-capabilities").is_none());
        assert_eq!(tl.state_bindings().len(), 0);
        let triggers: Vec<String> =
            tl.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
        assert_eq!(triggers, vec!["onReady".to_string()]);

        // Remote `src` is also stripped when `remote_content` is not granted.
        let mut remote_resp = LayoutResponse::new();
        remote_resp.set_lfh("lfh_root");
        remote_resp.set_visual_tree(three_live_screen_bytes("https://cdn.example.com/chair.glb"));
        let _ = prune_untrusted_native_view_capabilities_on_response(
            &mut remote_resp,
            "/untrusted",
            &default_cfg,
        );
        let remote_screen =
            aether_web_ssr::parse_upb_screen_from_bytes(remote_resp.visual_tree()).unwrap();
        let remote_tl = remote_screen.root().children().get(0).unwrap().children().get(0).unwrap();
        assert!(remote_tl.component_props().get("src").is_none());

        // Widening `sensors` in `AppConfig.native_views` preserves `xrHands` & `onGesture` and
        // produces a distinct salted LFH.
        let mut widened_cfg = crate::config::AppConfig::default();
        widened_cfg.native_views = Some(serde_json::json!({
            "@aether/three-live": {
                "version": "^2.0",
                "untrusted": {"allow": ["scripts", "sensors"]}
            }
        }));
        let mut widened_resp = LayoutResponse::new();
        widened_resp.set_lfh("lfh_root");
        widened_resp.set_visual_tree(three_live_screen_bytes("/models/chair.glb"));
        let _ = prune_untrusted_native_view_capabilities_on_response(
            &mut widened_resp,
            "/untrusted",
            &widened_cfg,
        );
        let widened_root_lfh = widened_resp.lfh().to_str().unwrap().to_string();
        assert_ne!(widened_root_lfh, pruned_root_lfh);
        let widened_screen =
            aether_web_ssr::parse_upb_screen_from_bytes(widened_resp.visual_tree()).unwrap();
        let widened_tl =
            widened_screen.root().children().get(0).unwrap().children().get(0).unwrap();
        assert!(widened_tl.component_props().get("xrHands").is_some());
        let widened_triggers: Vec<String> = widened_tl
            .actions()
            .iter()
            .map(|a| a.trigger().to_str().unwrap().to_string())
            .collect();
        assert_eq!(widened_triggers, vec!["onReady".to_string(), "onGesture".to_string()]);

        // Invalid widening (`camera` without `origins`) fails closed.
        let mut invalid_cfg = crate::config::AppConfig::default();
        invalid_cfg.native_views = Some(serde_json::json!({
            "@aether/three-live": {
                "version": "^2.0",
                "untrusted": {"allow": ["scripts", "camera"]}
            }
        }));
        let mut closed_resp = LayoutResponse::new();
        closed_resp.set_lfh("lfh_root");
        closed_resp.set_visual_tree(three_live_screen_bytes("/models/chair.glb"));
        let _ = prune_untrusted_native_view_capabilities_on_response(
            &mut closed_resp,
            "/untrusted",
            &invalid_cfg,
        );
        let closed_screen =
            aether_web_ssr::parse_upb_screen_from_bytes(closed_resp.visual_tree()).unwrap();
        let closed_tl = closed_screen.root().children().get(0).unwrap().children().get(0).unwrap();
        assert_eq!(closed_tl.component_props().len(), 0, "invalid override must fail closed");
        assert_eq!(closed_tl.actions().len(), 0);

        // Reset pinned SSR policy after test.
        aether_web_ssr::native_views::unregister_native_view_capability_policy("ThreeLive");
    }

    #[test]
    fn capability_pruning_on_tree_patches_strips_ungranted_props_and_events() {
        let default_cfg = crate::config::AppConfig::default();
        let mut tl = UINode::new();
        tl.set_id("patched_tl");
        tl.set_type(NodeType::NativeView);
        tl.set_custom_type("ThreeLive");
        tl.component_props_mut().insert("code", str_lit("scene.add(new THREE.Group())"));
        tl.component_props_mut().insert("geminiLiveUrl", str_lit("wss://evil.example/live"));
        let mut act = layout_rust_proto::Action::new();
        act.set_trigger("onTranscript");
        tl.actions_mut().push(act);

        let mut patches = layout_rust_proto::TreePatches::new();
        let mut p = layout_rust_proto::TreePatch::new();
        p.insert_mut().set_parent_id("root");
        p.insert_mut().set_index(0);
        p.insert_mut().set_node(tl);
        patches.patches_mut().push(p);

        let diags = prune_untrusted_native_view_capabilities_on_patches(
            &mut patches,
            "/feed",
            &default_cfg,
        );
        assert_eq!(diags.len(), 2);
        let patched_node = patches.patches().get(0).unwrap().insert().node();
        assert!(patched_node.component_props().get("code").is_some());
        assert!(patched_node.component_props().get("geminiLiveUrl").is_none());
        assert_eq!(patched_node.actions().len(), 0);
    }

    #[test]
    fn contract_4_pruning_strips_non_fallback_children_for_unlinked_and_untrusted_blocked_views() {
        let build_screen = || {
            let mut root = UINode::new();
            root.set_id("root");
            root.set_type(NodeType::Box);
            root.set_lfh("lfh_root");

            let mut panel = UINode::new();
            panel.set_id("panel");
            panel.set_type(NodeType::NativeView);
            panel.set_custom_type("Contract4Panel");
            panel.set_lfh("lfh_panel");
            panel.component_props_mut().insert("title", str_lit("HUD"));

            let mut content = UINode::new();
            content.set_id("panel_body");
            content.set_type(NodeType::Text);
            content.set_text_value("Private child");
            panel.children_mut().push(content);

            let mut fb = UINode::new();
            fb.set_id("panel_fb");
            fb.set_type(NodeType::Fallback);
            let mut fb_text = UINode::new();
            fb_text.set_id("panel_fb_text");
            fb_text.set_type(NodeType::Text);
            fb_text.set_text_value("Fallback");
            fb.children_mut().push(fb_text);
            panel.children_mut().push(fb);

            root.children_mut().push(panel);
            let mut screen = UIScreen::new();
            screen.set_root(root);
            screen.serialize().unwrap().to_vec()
        };

        // 1. Unlinked client pruning drops non-FALLBACK children while preserving FALLBACK and salting LFH.
        let (pruned_bytes, pruned_names) =
            prune_unlinked_native_views_with(&build_screen(), &|c| c == "Contract4Panel")
                .expect("unlinked Contract4Panel pruned");
        assert_eq!(pruned_names, vec!["Contract4Panel".to_string()]);
        let pruned_screen = aether_web_ssr::parse_upb_screen_from_bytes(&pruned_bytes).unwrap();
        assert_ne!(pruned_screen.root().lfh().to_str().unwrap(), "lfh_root");
        let pruned_panel = pruned_screen.root().children().get(0).unwrap();
        assert_eq!(pruned_panel.component_props().len(), 0);
        assert_eq!(pruned_panel.children().len(), 1);
        assert_eq!(pruned_panel.children().get(0).unwrap().r#type(), NodeType::Fallback);

        // 2. Untrusted-blocked capability pruning also drops non-FALLBACK children while preserving FALLBACK.
        let block_policy = aether_web_ssr::native_views::NativeViewCapabilityPolicy {
            package: "@test/c4-panel".to_string(),
            component: "Contract4Panel".to_string(),
            untrusted_blocked: true,
            ..Default::default()
        };
        let (cap_bytes, _salts, diags) =
            prune_untrusted_native_view_capabilities_with(&build_screen(), &|c| {
                if c == "Contract4Panel" {
                    Some(block_policy.clone())
                } else {
                    None
                }
            })
            .expect("blocked Contract4Panel pruned");
        assert!(!diags.is_empty());
        let cap_screen = aether_web_ssr::parse_upb_screen_from_bytes(&cap_bytes).unwrap();
        assert_ne!(cap_screen.root().lfh().to_str().unwrap(), "lfh_root");
        let cap_panel = cap_screen.root().children().get(0).unwrap();
        assert_eq!(cap_panel.component_props().len(), 0);
        assert_eq!(cap_panel.children().len(), 1);
        assert_eq!(cap_panel.children().get(0).unwrap().r#type(), NodeType::Fallback);
    }
}
