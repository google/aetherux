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

//! Plugin head tags, CSP hashes and assembling the page HTML chunks.

use super::*;

/// A plugin's position in the runtime's evaluation order
/// (`client/web/runtime/plugins.json`); an app's own plugins sort after every
/// built-in one (ties keep the caller's order, i.e. alphabetical).
pub fn plugin_order_rank(name: &str) -> usize {
    aether_runtime_plan::plugin_rank(name)
}

/// Whether `name` is one of the runtime's built-in plugins (`plugins.json`).
pub fn is_builtin_plugin(name: &str) -> bool {
    aether_runtime_plan::is_builtin_plugin(name)
}

/// The runtime's URL path (`<scripts_base>/aether.<hash>.js`).
fn runtime_script_path(web_head: Option<&WebHeadConfig>, hash: &str) -> String {
    let rel = format!("aether.{hash}.js");
    match web_head {
        Some(h) => h.script_path(&rel),
        None => format!("{APP_SCRIPTS_BASE}/{rel}"),
    }
}

pub fn format_plugins_head_tags(
    artifacts: &CanonicalLayoutArtifacts,
    plugins: &std::collections::BTreeMap<String, PluginDetails>,
) -> String {
    let cfg = WebHeadConfig { plugins: plugins.clone(), ..Default::default() };
    format_plugins_head_tags_and_csp_with_config(artifacts, &cfg).0.into_owned()
}

fn format_plugins_head_tags_and_csp_with_config<'a>(
    artifacts: &CanonicalLayoutArtifacts,
    head_config: &'a WebHeadConfig,
) -> (std::borrow::Cow<'a, str>, &'a [String], Option<&'a str>) {
    if head_config.plugins.is_empty() {
        return (std::borrow::Cow::Borrowed(""), &[], None);
    }
    let (import_map_tag, origins, import_map_csp_hash) = head_config.import_map_and_origins();
    let is_html_url_style = aether_common::route_url::UrlStyle::parse(&head_config.url_style)
        == aether_common::route_url::UrlStyle::Html;

    let mut preloads: Vec<(String, bool)> = Vec::new();
    // Lazy plugins preload in the runtime's plugin order (plugins.json),
    // the order the bundle imports and hydrates them in.
    let mut ordered: Vec<(&String, &PluginDetails)> = head_config.plugins.iter().collect();
    ordered.sort_by_key(|(name, _)| plugin_order_rank(name));
    for (name, details) in ordered {
        if details.load == "lazy" {
            let should_preload = match details.preload.as_str() {
                "eager" | "always" => true,
                "never" => false,
                _ => {
                    artifacts.has_feature(name)
                        || (name == "notifications"
                            && head_config
                                .notifications_policy_json
                                .as_deref()
                                .is_some_and(|s| !s.is_empty()))
                }
            };
            if should_preload {
                let chunk_path = head_config.plugin_chunk_path(name, details);
                let is_iife_plugin = name != "react_bridge";
                preloads.push((chunk_path, is_iife_plugin));
                for url in details.imports.values() {
                    if !preloads.iter().any(|(u, _)| u == url) {
                        preloads.push((url.clone(), false));
                    }
                }
                if name == "react_bridge" {
                    for view in artifacts.get_react_native_views() {
                        let comp_path = format!("/_aether/native_views/{}/web.js", view);
                        if !preloads.iter().any(|(u, _)| u == &comp_path) {
                            preloads.push((comp_path, false));
                        }
                    }
                }
            }
        }
    }

    if preloads.is_empty() {
        return (
            std::borrow::Cow::Borrowed(import_map_tag.as_str()),
            origins.as_slice(),
            import_map_csp_hash.as_deref(),
        );
    }

    let mut out = String::with_capacity(import_map_tag.len() + preloads.len() * 80);
    out.push_str(import_map_tag);
    for (url, is_iife_plugin) in preloads {
        let asset_url = crate::url_base::asset_url(&url);
        let escaped = html_escape_cow(&asset_url);
        if is_html_url_style && is_iife_plugin {
            out.push_str("  <script src=\"");
            out.push_str(&escaped);
            out.push_str("\" defer></script>\n");
        } else {
            out.push_str("  <link rel=\"modulepreload\" href=\"");
            out.push_str(&escaped);
            out.push_str("\">\n");
        }
    }

    (std::borrow::Cow::Owned(out), origins.as_slice(), import_map_csp_hash.as_deref())
}

/// Stamps how long the document took to parse up to the end of the screen,
/// from the `__ae_page_start` the head bootstrap script records.
pub(super) const RENDER_MS_JS: &str =
    "window.__ae_render_ms=performance.now()-window.__ae_page_start;";
pub(super) const RENDER_MS_TAG: &str =
    "<script>window.__ae_render_ms=performance.now()-window.__ae_page_start;</script>";

pub(super) fn render_ms_csp_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| crate::csp::script_hash_source(RENDER_MS_JS))
}

fn boot_csp_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| crate::csp::script_hash_source("window.Aether.boot();"))
}

fn embedded_runtime_csp_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| crate::csp::script_hash_source_wrapped_newlines(AETHERUX_JS_RUNTIME))
}

fn runtime_js_csp_hash(active_runtime_js: &str) -> String {
    if std::ptr::eq(active_runtime_js.as_ptr(), AETHERUX_JS_RUNTIME.as_ptr())
        && active_runtime_js.len() == AETHERUX_JS_RUNTIME.len()
    {
        return embedded_runtime_csp_hash().to_string();
    }
    thread_local! {
        static CUSTOM_RUNTIME_HASH: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
    }
    CUSTOM_RUNTIME_HASH.with(|cell| {
        if let Some((ref cached_js, ref cached_hash)) = *cell.borrow() {
            if cached_js == active_runtime_js {
                return cached_hash.clone();
            }
        }
        let hash = crate::csp::script_hash_source_wrapped_newlines(active_runtime_js);
        *cell.borrow_mut() = Some((active_runtime_js.to_string(), hash.clone()));
        hash
    })
}

fn host_bridge_script_and_csp_hash(js: &str) -> (String, String) {
    thread_local! {
        static HOST_BRIDGE_CACHE: std::cell::RefCell<Option<(String, String, String)>> =
            const { std::cell::RefCell::new(None) };
    }
    HOST_BRIDGE_CACHE.with(|cell| {
        if let Some((ref cached_js, ref cached_block, ref cached_hash)) = *cell.borrow() {
            if cached_js == js {
                return (cached_block.clone(), cached_hash.clone());
            }
        }
        let hash = crate::csp::script_hash_source_wrapped_newlines(js);
        let block = format!("<script id=\"{ID_BRIDGE}\">\n{js}\n</script>");
        *cell.borrow_mut() = Some((js.to_string(), block.clone(), hash.clone()));
        (block, hash)
    })
}

#[inline]
fn push_unique_hash(hashes: &mut Vec<String>, h: String) {
    if !hashes.contains(&h) {
        hashes.push(h);
    }
}

fn ensure_root_trusted_attr<'a>(
    shell_root_html: &'a str,
    is_trusted: bool,
) -> std::borrow::Cow<'a, str> {
    if !is_trusted {
        return std::borrow::Cow::Borrowed(shell_root_html);
    }
    let first_tag_end = shell_root_html.find('>').unwrap_or(shell_root_html.len());
    let first_tag = &shell_root_html[..first_tag_end];
    if first_tag.contains("ae-trusted=") {
        return std::borrow::Cow::Borrowed(shell_root_html);
    }
    const ID_ROOT_DQ: &str = "id=\"ae-root\"";
    const ID_ROOT_SQ: &str = "id='ae-root'";
    const TRUSTED_ATTR_STR: &str = " ae-trusted=\"true\"";
    if let Some(idx) = first_tag.find(ID_ROOT_DQ) {
        let mut owned = String::with_capacity(shell_root_html.len() + TRUSTED_ATTR_STR.len());
        let split_at = idx + ID_ROOT_DQ.len();
        owned.push_str(&shell_root_html[..split_at]);
        owned.push_str(TRUSTED_ATTR_STR);
        owned.push_str(&shell_root_html[split_at..]);
        std::borrow::Cow::Owned(owned)
    } else if let Some(idx) = first_tag.find(ID_ROOT_SQ) {
        let mut owned = String::with_capacity(shell_root_html.len() + TRUSTED_ATTR_STR.len());
        let split_at = idx + ID_ROOT_SQ.len();
        owned.push_str(&shell_root_html[..split_at]);
        owned.push_str(TRUSTED_ATTR_STR);
        owned.push_str(&shell_root_html[split_at..]);
        std::borrow::Cow::Owned(owned)
    } else {
        std::borrow::Cow::Borrowed(shell_root_html)
    }
}

pub fn build_aether_html_chunks_from_artifacts(
    artifacts: &CanonicalLayoutArtifacts,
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
    site_url: Option<&str>,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_with_bridge(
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
        site_url,
        None,
    )
}

pub fn build_aether_html_chunks_from_artifacts_with_bridge(
    artifacts: &CanonicalLayoutArtifacts,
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
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_with_bridge_and_config(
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
        site_url,
        host_bridge_js,
        None,
        None,
        true,
    )
}

pub fn build_aether_html_chunks_from_artifacts_with_bridge_and_config(
    artifacts: &CanonicalLayoutArtifacts,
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
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_full(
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
        site_url,
        host_bridge_js,
        framework_styles,
        None,
        web_head,
        compression_dictionary,
    )
}

pub fn build_aether_html_chunks_from_artifacts_full(
    artifacts: &CanonicalLayoutArtifacts,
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
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_with_options(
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
        site_url,
        host_bridge_js,
        framework_styles,
        framework_scripts,
        web_head,
        compression_dictionary,
        true,
    )
}

enum StateInput<'a> {
    JsonStr(&'a str),
    Parsed(Option<&'a serde_json::Value>),
}

#[allow(clippy::too_many_arguments)]
pub fn build_aether_html_chunks_from_artifacts_with_parsed_state(
    artifacts: &CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    req_state: Option<&serde_json::Value>,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
    inline_route_script: bool,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_impl(
        artifacts,
        css_content,
        css_hash,
        StateInput::Parsed(req_state),
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        site_url,
        host_bridge_js,
        framework_styles,
        framework_scripts,
        web_head,
        compression_dictionary,
        inline_route_script,
    )
}

pub fn build_aether_html_chunks_from_artifacts_with_options(
    artifacts: &CanonicalLayoutArtifacts,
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
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
    inline_route_script: bool,
) -> (String, String, Vec<String>, String) {
    build_aether_html_chunks_from_artifacts_impl(
        artifacts,
        css_content,
        css_hash,
        StateInput::JsonStr(state_json),
        client_version,
        is_standalone_page,
        theme,
        platform,
        scale,
        runtime_js,
        runtime_hash,
        is_development,
        site_url,
        host_bridge_js,
        framework_styles,
        framework_scripts,
        web_head,
        compression_dictionary,
        inline_route_script,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_aether_html_chunks_from_artifacts_impl(
    artifacts: &CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    state_input: StateInput<'_>,
    client_version: Option<&str>,
    is_standalone_page: bool,
    theme: Option<&str>,
    platform: Option<&str>,
    scale: Option<&str>,
    runtime_js: Option<&str>,
    runtime_hash: Option<&str>,
    is_development: bool,
    site_url: Option<&str>,
    host_bridge_js: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
    inline_route_script: bool,
) -> (String, String, Vec<String>, String) {
    let mut deferred_html_chunks = Vec::with_capacity(artifacts.deferred_fragments.len());
    let mut deferred_swap_hashes = Vec::with_capacity(artifacts.deferred_fragments.len());
    for frag in &artifacts.deferred_fragments {
        let tmpl_id = frag.slot_id.replace("slot", "tmpl");
        let swap_body = format!(
            "\n  document.getElementById('{placeholder_id}')?.replaceWith(document.getElementById('{tmpl_id}')?.content);\n",
            tmpl_id = tmpl_id,
            placeholder_id = frag.slot_id,
        );
        if is_standalone_page {
            deferred_swap_hashes.push(crate::csp::script_hash_source(&swap_body));
        }
        deferred_html_chunks.push(format!(
            "<template id=\"{tmpl_id}\">{}</template>\n<script>{swap_body}</script>",
            frag.html_content
        ));
    }

    let active_runtime_js = runtime_js.unwrap_or(AETHERUX_JS_RUNTIME);
    let computed_hash;
    let active_runtime_hash = if let Some(h) = runtime_hash {
        h
    } else {
        let raw_h = crate::fnv1a_hash_bytes(active_runtime_js.as_bytes());
        computed_hash = format!("{:08x}", raw_h as u32);
        &computed_hash
    };

    let is_warm_client = !inline_route_script
        || client_version == Some("warm")
        || client_version == Some(active_runtime_hash);

    let script_strategy =
        framework_scripts.map(|s| s.inline).unwrap_or(crate::css::ScriptInlineStrategy::Cold);

    let should_inline_script = if !inline_route_script {
        false
    } else {
        match script_strategy {
            crate::css::ScriptInlineStrategy::Always => true,
            crate::css::ScriptInlineStrategy::Never => false,
            crate::css::ScriptInlineStrategy::Cold => !is_warm_client,
        }
    };

    // The runtime's *executing* tag always lives in the body, immediately before
    // the route script (the program), so a warm and a cold page have the
    // same phase layout (see `chunk2_engine` below). Only the delivery shape
    // differs: a cold client gets the runtime inlined plus a `modulepreload` in
    // the head that pulls the hashed external copy into the HTTP cache for the
    // next visit; a warm client, which declared that hash, gets a `src` tag
    // that is a cache hit. Under `ScriptInlineStrategy::Always` every visit
    // inlines the runtime, so nothing would ever read that cached copy and the
    // preload is only a wasted fetch.
    let (runtime_preload_tag, runtime_tag, runtime_csp_hash) = if is_standalone_page {
        if should_inline_script {
            let csp_hash = runtime_js_csp_hash(active_runtime_js);
            (
                if script_strategy == crate::css::ScriptInlineStrategy::Always
                    || web_head.is_some_and(|h| {
                        aether_common::route_url::UrlStyle::parse(&h.url_style)
                            == aether_common::route_url::UrlStyle::Html
                    })
                {
                    String::new()
                } else {
                    format!(
                        r#"<link rel="modulepreload" href="{}">"#,
                        crate::url_base::asset_url(&runtime_script_path(
                            web_head,
                            active_runtime_hash,
                        ))
                    )
                },
                format!(
                    r#"<script type="module" id="{}" {}="{hash}">
{}
</script>
"#,
                    ID_RUNTIME,
                    ATTR_HASH,
                    active_runtime_js,
                    hash = active_runtime_hash
                ),
                Some(csp_hash),
            )
        } else {
            (
                String::new(),
                format!(
                    r#"<script type="module" id="{}" src="{}" {}="{hash}"></script>
"#,
                    ID_RUNTIME,
                    crate::url_base::asset_url(&runtime_script_path(web_head, active_runtime_hash)),
                    ATTR_HASH,
                    hash = active_runtime_hash
                ),
                None,
            )
        }
    } else {
        (String::new(), String::new(), None)
    };
    // The boot phase: the single place where the platform (`__AE_RUNTIME__`)
    // and the program (the route script) meet. Module scripts execute in
    // document order once parsing is complete, so this runs after both
    // definition bundles and after every streamed deferred fragment. No
    // optional chaining: a missing runtime is a broken page and must say so.
    let boot_tag: &str = if is_standalone_page {
        r#"<script type="module" id="__AE_BOOT__">window.Aether.boot();</script>"#
    } else {
        ""
    };

    let (host_bridge_block, host_bridge_csp_hash) =
        if is_development && is_standalone_page && inline_route_script {
            if let Some(js) = host_bridge_js.map(str::trim).filter(|s| !s.is_empty()) {
                let (block, hash) = host_bridge_script_and_csp_hash(js);
                (block, Some(hash))
            } else {
                (String::new(), None)
            }
        } else {
            (String::new(), None)
        };

    // The route's own inline CSS. No id: `__AE_INLINE_STYLES__` names the app
    // style sheet, which SPA navigation swaps by that id.
    let inlined_css_trimmed = artifacts.inlined_css.trim();
    let inlined_css_block = if !inlined_css_trimmed.is_empty() {
        let safe_css = escape_inline_style(inlined_css_trimmed);
        format!("  <style>\n{safe_css}\n  </style>\n")
    } else {
        String::new()
    };

    let mut modular_style_tags = String::new();
    for url in &artifacts.route_style_urls {
        let id_attr = if url.contains("aether-camera") {
            " id=\"__AE_CAMERA_STYLES__\""
        } else if url.contains("aether-lightbox") {
            " id=\"__AE_LIGHTBOX_STYLES__\""
        } else {
            ""
        };
        modular_style_tags.push_str("  <link");
        modular_style_tags.push_str(id_attr);
        modular_style_tags.push_str(" rel=\"stylesheet\" href=\"");
        modular_style_tags.push_str(&html_escape_cow(&crate::url_base::asset_url(url)));
        modular_style_tags.push_str("\">\n");
    }

    let default_styles_cfg = crate::css::FrameworkStylesConfig::default();
    let effective_styles_cfg = framework_styles.unwrap_or(&default_styles_cfg);
    let default_head_cfg = WebHeadConfig::default();
    let effective_head_cfg = web_head.unwrap_or(&default_head_cfg);

    let style_link_tag = format_style_tag_with_strategy(
        if inline_route_script { css_content } else { "" },
        css_hash,
        if inline_route_script {
            effective_styles_cfg.inline
        } else {
            crate::css::StyleInlineStrategy::Never
        },
        compression_dictionary && !is_development,
    );

    // The page carries the route's code as its route script, one module
    // (expression manifest, then the trusted module), inlined on navigations
    // (`inline_route_script == true`) or referenced via `src` on SPA fetches
    // (`inline_route_script == false`). An untrusted route's script lives only
    // in its sandbox script, named by `__AE_SYSTEM__.sandbox_script`.
    let scripts = &artifacts.route_scripts;
    let (route_code_tags, route_code_csp_hash): (&str, Option<&str>) = if scripts.page_js.is_empty()
    {
        ("", None)
    } else if !inline_route_script {
        let tag = artifacts.render_cache.external_route_script.get_or_init(|| {
            scripts
                .page_path(&artifacts.route)
                .map(|p| {
                    let url = crate::html::route_scripts::route_script_url(&p);
                    format!(
                        "<script type=\"module\" src=\"{url}\" {attr}=\"{url}\" ae-route-bytes=\"{bytes}\"></script>\n",
                        url = url,
                        attr = crate::html::route_scripts::ATTR_ROUTE_SCRIPT,
                        bytes = scripts.page_js.len(),
                    )
                })
                .unwrap_or_default()
        });
        (tag.as_str(), None)
    } else {
        let (tag, hash) = artifacts.render_cache.inline_route_script.get_or_init(|| {
            let src_attr = scripts
                .page_path(&artifacts.route)
                .map(|p| {
                    format!(
                        " {}=\"{}\"",
                        crate::html::route_scripts::ATTR_ROUTE_SCRIPT,
                        crate::html::route_scripts::route_script_url(&p),
                    )
                })
                .unwrap_or_default();
            let escaped = crate::js::escape_inline_script(&scripts.page_js);
            let csp_hash = crate::csp::script_hash_source_wrapped_newlines(&escaped);
            (format!("<script type=\"module\"{src_attr}>\n{escaped}\n</script>\n"), csp_hash)
        });
        (tag.as_str(), if is_standalone_page { Some(hash.as_str()) } else { None })
    };

    fn extract_sys_str<'a>(
        val: &'a serde_json::Value,
        key: &str,
        flat_key: &str,
    ) -> Option<&'a str> {
        val.get(flat_key)
            .and_then(|v| v.as_str())
            .or_else(|| val.get("sys").and_then(|s| s.get(key)).and_then(|v| v.as_str()))
            .filter(|s| !s.is_empty())
    }

    let (merged_state_str, rendered_root, state_sys_locale, state_sys_dir, state_sys_os): (
        std::borrow::Cow<'_, str>,
        std::borrow::Cow<'_, str>,
        Option<String>,
        Option<String>,
        Option<&'static str>,
    ) = {
        let art_obj_opt = artifacts.dynamic_state.as_object();
        let art_is_empty = art_obj_opt.is_none_or(|m| m.is_empty());

        match state_input {
            StateInput::JsonStr(state_json) => {
                let trimmed = state_json.trim();
                let state_is_empty = trimmed.is_empty() || trimmed == "{}";

                if state_is_empty && art_is_empty {
                    (
                        std::borrow::Cow::Borrowed("{}"),
                        std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str()),
                        None,
                        None,
                        None,
                    )
                } else {
                    let (default_raw, _, _) = artifacts.default_state_strings();
                    if state_is_empty || trimmed == default_raw.as_str() {
                        let loc = extract_sys_str(&artifacts.dynamic_state, "locale", "sys.locale")
                            .map(str::to_string);
                        let dir = extract_sys_str(&artifacts.dynamic_state, "dir", "sys.dir")
                            .map(str::to_string);
                        let os = extract_sys_str(&artifacts.dynamic_state, "os", "sys.os")
                            .and_then(aether_style_kv::media::parse_media_os)
                            .map(|o| o.as_str());
                        (
                            std::borrow::Cow::Borrowed(
                                artifacts.default_clean_state_escaped(is_development),
                            ),
                            std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str()),
                            loc,
                            dir,
                            os,
                        )
                    } else {
                        let mut final_state_val: serde_json::Value = if state_is_empty {
                            artifacts.dynamic_state.clone()
                        } else {
                            serde_json::from_str(state_json)
                                .unwrap_or_else(|_| serde_json::json!({}))
                        };
                        if !state_is_empty {
                            if let Some(final_obj) = final_state_val.as_object_mut() {
                                if let Some(art_obj) = art_obj_opt {
                                    for (k, v) in art_obj {
                                        if !final_obj.contains_key(k) {
                                            final_obj.insert(k.clone(), v.clone());
                                        }
                                    }
                                }
                            } else if final_state_val.is_null() {
                                final_state_val = artifacts.dynamic_state.clone();
                            }
                        }
                        let root = if state_is_empty {
                            std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str())
                        } else {
                            artifacts.render_shell_root_with_state(&final_state_val)
                        };
                        let loc = extract_sys_str(&final_state_val, "locale", "sys.locale")
                            .map(str::to_string);
                        let dir =
                            extract_sys_str(&final_state_val, "dir", "sys.dir").map(str::to_string);
                        let os = extract_sys_str(&final_state_val, "os", "sys.os")
                            .and_then(aether_style_kv::media::parse_media_os)
                            .map(|o| o.as_str());
                        if let Some(final_obj) = final_state_val.as_object_mut() {
                            if let Some(sys_val) = final_obj.get("sys") {
                                if sys_val.is_object()
                                    && (sys_val.get("theme").is_some()
                                        || sys_val.get("platform").is_some()
                                        || sys_val.get("os").is_some()
                                        || sys_val.get("locale").is_some()
                                        || sys_val.get("dir").is_some())
                                {
                                    final_obj.remove("sys");
                                }
                            }
                            if !is_development {
                                final_obj.remove("diagnostics");
                            }
                            final_obj.remove("__i18n_messages");
                            final_obj.remove("__i18n_screen_locale");
                        }
                        let raw_str = serde_json::to_string(&final_state_val)
                            .unwrap_or_else(|_| state_json.to_string());
                        (
                            std::borrow::Cow::Owned(crate::js::json_in_script(&raw_str)),
                            root,
                            loc,
                            dir,
                            os,
                        )
                    }
                }
            }
            StateInput::Parsed(req_state_opt) => {
                let req_obj_opt = req_state_opt.and_then(|v| v.as_object());
                let state_is_empty = req_obj_opt.is_none_or(|m| m.is_empty());

                if state_is_empty && art_is_empty {
                    (
                        std::borrow::Cow::Borrowed("{}"),
                        std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str()),
                        None,
                        None,
                        None,
                    )
                } else if state_is_empty {
                    let default_clean_escaped =
                        artifacts.default_clean_state_escaped(is_development);
                    let loc = extract_sys_str(&artifacts.dynamic_state, "locale", "sys.locale")
                        .map(str::to_string);
                    let dir = extract_sys_str(&artifacts.dynamic_state, "dir", "sys.dir")
                        .map(str::to_string);
                    let os = extract_sys_str(&artifacts.dynamic_state, "os", "sys.os")
                        .and_then(aether_style_kv::media::parse_media_os)
                        .map(|o| o.as_str());
                    (
                        std::borrow::Cow::Borrowed(default_clean_escaped),
                        std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str()),
                        loc,
                        dir,
                        os,
                    )
                } else {
                    let req_val = req_state_opt.unwrap_or(&artifacts.dynamic_state);
                    let is_stripped_sys = |sys_val: &serde_json::Value| {
                        sys_val.is_object()
                            && (sys_val.get("theme").is_some()
                                || sys_val.get("platform").is_some()
                                || sys_val.get("os").is_some()
                                || sys_val.get("locale").is_some()
                                || sys_val.get("dir").is_some())
                    };
                    let (
                        missing_default,
                        has_sys_to_strip,
                        has_diag_to_strip,
                        matches_default_clean,
                    ) = if state_is_empty {
                        (true, false, false, false)
                    } else if let Some(req_obj) = req_obj_opt {
                        let sys_strip = req_obj.get("sys").is_some_and(is_stripped_sys);
                        let is_sys_only =
                            sys_strip && req_obj.len() == 1 && !artifacts.has_sys_repeater_slot();
                        if is_sys_only {
                            (!art_is_empty, true, false, true)
                        } else {
                            let missing = art_obj_opt.is_some_and(|art_obj| {
                                art_obj.keys().any(|k| !req_obj.contains_key(k))
                            });
                            let diag_strip = (!is_development
                                && req_obj.contains_key("diagnostics"))
                                || req_obj.contains_key("__i18n_messages")
                                || req_obj.contains_key("__i18n_screen_locale");
                            let matches_clean = !missing && {
                                let req_kept_iter = req_obj.iter().filter(|(k, v)| {
                                    !(*k == "sys" && is_stripped_sys(v))
                                        && !(*k == "diagnostics" && !is_development)
                                        && *k != "__i18n_messages"
                                        && *k != "__i18n_screen_locale"
                                });
                                if let Some(art_obj) = art_obj_opt {
                                    let art_kept_count = art_obj
                                        .iter()
                                        .filter(|(k, v)| {
                                            !(*k == "sys" && is_stripped_sys(v))
                                                && !(*k == "diagnostics" && !is_development)
                                                && *k != "__i18n_messages"
                                                && *k != "__i18n_screen_locale"
                                        })
                                        .count();
                                    let mut req_kept_count = 0usize;
                                    let mut all_eq = true;
                                    for (k, v) in req_kept_iter {
                                        req_kept_count += 1;
                                        if art_obj.get(k) != Some(v) {
                                            all_eq = false;
                                            break;
                                        }
                                    }
                                    all_eq && req_kept_count == art_kept_count
                                } else {
                                    req_kept_iter.count() == 0
                                }
                            };
                            (missing, sys_strip, diag_strip, matches_clean)
                        }
                    } else {
                        (true, false, false, false)
                    };
                    let needs_merge_or_strip =
                        missing_default || has_sys_to_strip || has_diag_to_strip;

                    if matches_default_clean {
                        // Zero-clone, zero-serialize fast path: `req_val` has
                        // every default key (or only `sys` metadata) and
                        // its stripped state matches `artifacts.default_state_strings()`.
                        let root = artifacts.render_shell_root_with_default_clean_state(req_val);
                        let loc = extract_sys_str(req_val, "locale", "sys.locale")
                            .or_else(|| {
                                extract_sys_str(&artifacts.dynamic_state, "locale", "sys.locale")
                            })
                            .map(str::to_string);
                        let dir = extract_sys_str(req_val, "dir", "sys.dir")
                            .or_else(|| extract_sys_str(&artifacts.dynamic_state, "dir", "sys.dir"))
                            .map(str::to_string);
                        let os = extract_sys_str(req_val, "os", "sys.os")
                            .or_else(|| extract_sys_str(&artifacts.dynamic_state, "os", "sys.os"))
                            .and_then(aether_style_kv::media::parse_media_os)
                            .map(|o| o.as_str());
                        let clean_str = if art_is_empty {
                            "{}"
                        } else {
                            artifacts.default_clean_state_escaped(is_development)
                        };
                        (std::borrow::Cow::Borrowed(clean_str), root, loc, dir, os)
                    } else if !needs_merge_or_strip {
                        // Zero-clone fast path: `req_val` already contains every
                        // key and needs no `sys`/`diagnostics` stripping.
                        let root = artifacts.render_shell_root_with_state(req_val);
                        let loc =
                            extract_sys_str(req_val, "locale", "sys.locale").map(str::to_string);
                        let dir = extract_sys_str(req_val, "dir", "sys.dir").map(str::to_string);
                        let os = extract_sys_str(req_val, "os", "sys.os")
                            .and_then(aether_style_kv::media::parse_media_os)
                            .map(|o| o.as_str());
                        let raw_str =
                            serde_json::to_string(req_val).unwrap_or_else(|_| "{}".to_string());
                        (
                            std::borrow::Cow::Owned(crate::js::json_in_script(&raw_str)),
                            root,
                            loc,
                            dir,
                            os,
                        )
                    } else {
                        let mut final_state_val: serde_json::Value = if state_is_empty {
                            artifacts.dynamic_state.clone()
                        } else {
                            req_val.clone()
                        };
                        if !state_is_empty {
                            if let Some(final_obj) = final_state_val.as_object_mut() {
                                if let Some(art_obj) = art_obj_opt {
                                    for (k, v) in art_obj {
                                        if !final_obj.contains_key(k) {
                                            final_obj.insert(k.clone(), v.clone());
                                        }
                                    }
                                }
                            }
                        }
                        let root = if state_is_empty {
                            std::borrow::Cow::Borrowed(artifacts.shell_root_html.as_str())
                        } else {
                            artifacts.render_shell_root_with_state(&final_state_val)
                        };
                        let loc = extract_sys_str(&final_state_val, "locale", "sys.locale")
                            .map(str::to_string);
                        let dir =
                            extract_sys_str(&final_state_val, "dir", "sys.dir").map(str::to_string);
                        let os = extract_sys_str(&final_state_val, "os", "sys.os")
                            .and_then(aether_style_kv::media::parse_media_os)
                            .map(|o| o.as_str());
                        if let Some(final_obj) = final_state_val.as_object_mut() {
                            if let Some(sys_val) = final_obj.get("sys") {
                                if sys_val.is_object()
                                    && (sys_val.get("theme").is_some()
                                        || sys_val.get("platform").is_some()
                                        || sys_val.get("os").is_some()
                                        || sys_val.get("locale").is_some()
                                        || sys_val.get("dir").is_some())
                                {
                                    final_obj.remove("sys");
                                }
                            }
                            if !is_development {
                                final_obj.remove("diagnostics");
                            }
                            final_obj.remove("__i18n_messages");
                            final_obj.remove("__i18n_screen_locale");
                        }
                        let raw_str = serde_json::to_string(&final_state_val)
                            .unwrap_or_else(|_| "{}".to_string());
                        (
                            std::borrow::Cow::Owned(crate::js::json_in_script(&raw_str)),
                            root,
                            loc,
                            dir,
                            os,
                        )
                    }
                }
            }
        }
    };

    let locale_val: std::borrow::Cow<'_, str> = state_sys_locale
        .as_deref()
        .and_then(aether_common::locale_direction::canonicalize_tag)
        .map(std::borrow::Cow::Owned)
        .unwrap_or(std::borrow::Cow::Borrowed("en"));
    let doc_lang: std::borrow::Cow<'_, str> = artifacts
        .language_tag
        .as_deref()
        .and_then(aether_common::locale_direction::canonicalize_tag)
        .map(std::borrow::Cow::Owned)
        .unwrap_or_else(|| locale_val.clone());
    let dir_val: &str = match artifacts.layout_direction.as_deref().or(state_sys_dir.as_deref()) {
        Some("rtl") => "rtl",
        Some("ltr") => "ltr",
        _ => aether_common::locale_direction::direction_for_tag(&doc_lang).as_str(),
    };

    let fragment_wrapper = ensure_root_trusted_attr(&rendered_root, artifacts.is_trusted);

    let (chunk1, chunk2_tail) = if is_standalone_page {
        let screen_title: std::borrow::Cow<'_, str> = if !artifacts.page_title.is_empty() {
            html_escape_cow(&artifacts.page_title)
        } else {
            std::borrow::Cow::Borrowed("AetherUX Application")
        };
        let theme_cls = match theme {
            Some("dark") => "theme-dark",
            Some("light") => "theme-light",
            _ => "",
        };
        let theme_attr = match theme {
            Some("dark") => " data-theme=\"dark\"",
            Some("light") => " data-theme=\"light\"",
            _ => "",
        };
        let os_attr: std::borrow::Cow<'_, str> = match state_sys_os {
            Some(os) => std::borrow::Cow::Owned(format!(" data-os=\"{os}\"")),
            None => std::borrow::Cow::Borrowed(""),
        };
        // `platform` and `scale` are request parameters. The platform becomes
        // one class token, so it has to be one token; the scale becomes a CSS
        // number, so it has to be one. Anything else takes the default.
        let platform_cls = match platform {
            Some(p) if is_class_token(p) => Some(p),
            _ => None,
        };
        let body_classes: std::borrow::Cow<'_, str> = match platform_cls {
            None => std::borrow::Cow::Borrowed(""),
            Some(p) => std::borrow::Cow::Owned(format!("platform-{p}")),
        };
        let html_classes: std::borrow::Cow<'_, str> = match (theme_cls.is_empty(), platform_cls) {
            (true, None) => std::borrow::Cow::Borrowed(""),
            (false, None) => std::borrow::Cow::Borrowed(theme_cls),
            (true, Some(p)) => std::borrow::Cow::Owned(format!("platform-{p}")),
            (false, Some(p)) => std::borrow::Cow::Owned(format!("{theme_cls} platform-{p}")),
        };
        let font_scale = scale.filter(|s| is_css_number(s)).unwrap_or("1.0");

        let seo_meta_tags =
            format_seo_meta_tags_for_locale(artifacts, site_url, effective_head_cfg, &locale_val);
        let (bootstrap_script, bootstrap_csp_hash) =
            format_bootstrap_head_script_and_hash(theme, effective_styles_cfg.color_scheme);
        // The head bootstrap script stamps `__ae_page_start`; without it there
        // is no start to measure the render from, so no render timer either.
        let render_ms_tag = if bootstrap_csp_hash.is_some() { RENDER_MS_TAG } else { "" };
        // Answers media queries and, where asked, publishes live viewport
        // dimensions. Gated on the page needing one or the other, so it is ""
        // on most pages. Emitted in the head, before hydration, so the first
        // evaluation of a binding already has the right answer.
        let (media_query_script, media_query_csp_hash) =
            format_media_query_script_and_hash(artifacts);
        let mut favicons_block: std::borrow::Cow<'_, str> = if effective_head_cfg.favicons {
            std::borrow::Cow::Owned(
                effective_head_cfg.icon_assets.unwrap_or(IconAssets::ALL).link_tags(),
            )
        } else {
            std::borrow::Cow::Borrowed("")
        };
        if effective_head_cfg.web_app_manifest {
            favicons_block.to_mut().push_str(&format!(
                "  <link rel=\"manifest\" href=\"{}\">\n",
                crate::url_base::asset_url("/site.webmanifest")
            ));
        }

        let (plugins_head_tags, import_map_origins, import_map_csp_hash) =
            format_plugins_head_tags_and_csp_with_config(artifacts, effective_head_cfg);

        // Assemble the page's Content Security Policy directly from the inline
        // scripts SSR owns (in exact document order) and the configured import
        // map origins, without concatenating or re-scanning the HTML document.
        let mut csp_hashes = Vec::with_capacity(8);
        if let Some(h) = host_bridge_csp_hash {
            push_unique_hash(&mut csp_hashes, h);
        }
        if let Some(h) = bootstrap_csp_hash {
            push_unique_hash(&mut csp_hashes, h);
        }
        if let Some(h) = media_query_csp_hash {
            push_unique_hash(&mut csp_hashes, h.to_string());
        }
        if let Some(h) = import_map_csp_hash {
            push_unique_hash(&mut csp_hashes, h.to_string());
        }
        if !render_ms_tag.is_empty() {
            push_unique_hash(&mut csp_hashes, render_ms_csp_hash().to_string());
        }
        if let Some(h) = runtime_csp_hash {
            push_unique_hash(&mut csp_hashes, h);
        }
        if let Some(h) = route_code_csp_hash {
            push_unique_hash(&mut csp_hashes, h.to_string());
        }
        push_unique_hash(&mut csp_hashes, boot_csp_hash().to_string());
        for h in deferred_swap_hashes {
            push_unique_hash(&mut csp_hashes, h);
        }
        let self_origin = if web_head.is_some_and(|h| {
            aether_common::route_url::UrlStyle::parse(&h.url_style)
                == aether_common::route_url::UrlStyle::Html
        }) {
            site_url.and_then(crate::csp::url_origin)
        } else {
            None
        };
        let needs_wasm_unsafe_eval = artifacts.required_components.iter().any(|comp| {
            crate::native_views::native_view_schema(comp)
                .is_some_and(|schema| schema.wasm_unsafe_eval)
        });
        let script_origins: std::borrow::Cow<'_, [String]> = if needs_wasm_unsafe_eval {
            let mut v = Vec::with_capacity(import_map_origins.len() + 1);
            v.push("'wasm-unsafe-eval'".to_string());
            v.extend_from_slice(import_map_origins);
            std::borrow::Cow::Owned(v)
        } else {
            std::borrow::Cow::Borrowed(import_map_origins)
        };
        let mut policy = crate::csp::policy_from_sources_with_self_origin(
            &script_origins,
            &csp_hashes,
            None,
            self_origin.as_deref(),
        );
        if is_development && policy.ends_with("trusted-types aether") {
            policy.push_str(" goog#html");
        }
        let csp_meta_tag = crate::csp::meta_tag(&policy);

        let c1 = format!(
            r#"<!DOCTYPE html>
<html lang="{doc_lang}" dir="{dir_val}" class="{html_classes}"{theme_attr}{os_attr}{platform_style_attr} style="--sys-font-scale: {font_scale};">
<head>
  <meta charset="utf-8">
  {csp_meta_tag}
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>{title}</title>
{favicons_block}{seo_meta_tags}
  {style_link_tag}
{inlined_css_block}{modular_style_tags}  {host_bridge_block}
  {bootstrap_script}
  {media_query_script}
  {runtime_preload_tag}
{plugins_head_tags}</head>
<body class="{body_classes}">
{fragment_wrapper}
{render_ms_tag}"#,
            doc_lang = doc_lang,
            dir_val = dir_val,
            csp_meta_tag = csp_meta_tag,
            fragment_wrapper = fragment_wrapper,
            title = screen_title,
            favicons_block = favicons_block,
            seo_meta_tags = seo_meta_tags,
            bootstrap_script = bootstrap_script,
            host_bridge_block = host_bridge_block,
            style_link_tag = style_link_tag,
            inlined_css_block = inlined_css_block,
            modular_style_tags = modular_style_tags,
            runtime_preload_tag = runtime_preload_tag,
            plugins_head_tags = plugins_head_tags,
            html_classes = html_classes,
            body_classes = body_classes,
            theme_attr = theme_attr,
            os_attr = os_attr,
            platform_style_attr = web_head.map(WebHeadConfig::platform_style_attr).unwrap_or(""),
            font_scale = font_scale,
        );
        (c1, "\n</body>\n</html>")
    } else {
        (format!("{}\n{}", inlined_css_block, fragment_wrapper), "")
    };

    let mut companion_scripts = String::new();
    if artifacts.is_trusted {
        if let Some(ref urls) = artifacts.script_urls {
            for url in urls {
                companion_scripts.push_str("<script src=\"");
                companion_scripts.push_str(&html_escape_cow(url));
                companion_scripts.push_str("\"></script>\n");
            }
        }
    }

    let theme_val = match theme {
        Some("dark") => "dark",
        Some("light") => "light",
        _ => "system",
    };
    let plat_val = match platform {
        Some("mweb" | "dweb") | None => "web",
        Some(p) => p,
    };
    let scale_val = scale.unwrap_or("1.0");
    let prefetch_val = artifacts.prefetch.as_deref().unwrap_or("hover");
    // An untrusted route's script is the sandbox frame's to load; the page
    // only names it.
    let sandbox_script_url = artifacts
        .route_scripts
        .sandbox_path(&artifacts.route)
        .map(|p| crate::html::route_scripts::route_script_url(&p));
    let route_js_bytes = artifacts.route_scripts.page_js.len()
        + artifacts.route_scripts.sandbox_js.as_ref().map(|s| s.len()).unwrap_or(0);
    // __AE_SYSTEM__ metadata tag (keys in insertion order without allocating a Map)
    let mut system_tag = String::with_capacity(224);
    system_tag.push_str("<script id=\"");
    system_tag.push_str(ID_SYSTEM);
    system_tag.push_str("\" type=\"application/json\">{\"is_trusted\":");
    system_tag.push_str(if artifacts.is_trusted { "true" } else { "false" });
    system_tag.push_str(",\"theme\":");
    system_tag.push_str(&crate::js::quote(theme_val));
    system_tag.push_str(",\"platform\":");
    system_tag.push_str(&crate::js::quote(plat_val));
    if let Some(os_val) = state_sys_os {
        system_tag.push_str(",\"os\":");
        system_tag.push_str(&crate::js::quote(os_val));
    }
    system_tag.push_str(",\"scale\":");
    system_tag.push_str(&crate::js::quote(scale_val));
    system_tag.push_str(",\"locale\":");
    system_tag.push_str(&crate::js::quote(&locale_val));
    system_tag.push_str(",\"dir\":");
    system_tag.push_str(&crate::js::quote(dir_val));
    if doc_lang != locale_val {
        system_tag.push_str(",\"lang\":");
        system_tag.push_str(&crate::js::quote(&doc_lang));
    }
    system_tag.push_str(",\"prefetch\":");
    system_tag.push_str(&crate::js::quote(prefetch_val));
    // `sys.base_path` / `sys.url_style` (aether_common::route_url): where the
    // app's routes and assets live, and how the address bar shows a route.
    let base_path = aether_common::route::normalize_base_path(&effective_head_cfg.base_path);
    if !base_path.is_empty() {
        system_tag.push_str(",\"base_path\":");
        system_tag.push_str(&crate::js::quote(&base_path));
    }
    if let Some(decoder) = effective_head_cfg.qr_decoder.as_deref().filter(|d| !d.is_empty()) {
        system_tag.push_str(",\"qr_decoder\":");
        system_tag.push_str(&crate::js::quote(decoder));
    }
    let url_style = aether_common::route_url::UrlStyle::parse(&effective_head_cfg.url_style);
    if url_style != aether_common::route_url::UrlStyle::Clean {
        system_tag.push_str(",\"url_style\":");
        system_tag.push_str(&crate::js::quote(url_style.as_str()));
    }
    if effective_head_cfg.locale_url_prefix && effective_head_cfg.supported_locales.len() > 1 {
        // Locale URL prefixes: the runtime keeps `/<tag>/` on navigations and
        // rewrites it on `changeLanguage`.
        system_tag.push_str(",\"locale_prefix\":{\"locales\":[");
        for (i, loc) in effective_head_cfg.supported_locales.iter().enumerate() {
            if i > 0 {
                system_tag.push(',');
            }
            system_tag.push_str(&crate::js::quote(loc));
        }
        system_tag.push_str("],\"default\":");
        system_tag.push_str(&crate::js::quote(&effective_head_cfg.default_locale));
        system_tag.push_str(",\"prefix_default\":");
        system_tag.push_str(if effective_head_cfg.prefix_default_locale {
            "true"
        } else {
            "false"
        });
        system_tag.push('}');
    }
    system_tag.push_str(",\"allowed_rpc\":[");
    for (i, rpc) in artifacts.allowed_rpcs.iter().enumerate() {
        if i > 0 {
            system_tag.push(',');
        }
        system_tag.push_str(&crate::js::quote(rpc));
    }
    system_tag.push(']');
    if let Some(ref url) = sandbox_script_url {
        system_tag.push_str(",\"sandbox_script\":");
        system_tag.push_str(&crate::js::quote(url));
    }
    if (is_development || !inline_route_script) && route_js_bytes > 0 {
        use std::fmt::Write as _;
        let _ = write!(system_tag, ",\"route_js_bytes\":{route_js_bytes}");
    }
    if let Some(ref msgs_json) = artifacts.messages_json {
        if !msgs_json.is_empty() && msgs_json != "{}" {
            system_tag.push_str(",\"messages\":");
            system_tag.push_str(&crate::js::json_in_script(msgs_json));
        }
    }
    system_tag.push_str("}</script>\n");

    // Boot contract (docs/web.md, "Boot sequence"). Three phases, in document
    // order, identical for warm and cold pages:
    //
    //   definition  `__AE_RUNTIME__` (platform) and the route script (program)
    //               are module scripts that only *define*. Neither may observe
    //               the other while evaluating, so their relative order is a
    //               convention (runtime first), not a dependency.
    //   tables      offline and resources are JSON tags; their position among
    //               the modules is immaterial.
    //   boot        `__AE_BOOT__` calls `Aether.boot()`, the only place the two
    //               definition bundles meet. It runs after both, and after every
    //               streamed deferred fragment, because module scripts execute
    //               in document order once parsing is complete.
    //
    // Companion scripts (`script_urls`) are classic and run during parsing; a
    // companion that needs the hydrated page listens for `aether:init-complete`.
    // The app's host functions (host_functions.md): a module script after
    // the runtime, so it registers into the runtime's registry before boot.
    // Full pages only; the URL is the bundler's, never route content.
    // Native-view package `web.host_functions` scripts: deferred classic scripts
    // loaded after the runtime and before the app's own `host_functions_script`
    // so app overrides win, `document.currentScript` stays populated, and routes
    // without the view element still register the package's host functions.
    // Deduplicated against earlier tags, companion `script_urls`,
    // `host_functions_script`, and script `src` already rendered in `chunk1`
    // (such as a package's `web.html` template referencing the same script).
    let mut package_host_functions_tags = String::new();
    if is_standalone_page && !effective_head_cfg.package_host_functions_scripts.is_empty() {
        let mut seen = std::collections::HashSet::new();
        if let Some(app_hf) = effective_head_cfg.host_functions_script.as_deref() {
            if !app_hf.is_empty() {
                seen.insert(app_hf.to_string());
                seen.insert(crate::url_base::asset_url(app_hf).into_owned());
            }
        }
        if artifacts.is_trusted {
            if let Some(ref urls) = artifacts.script_urls {
                for u in urls {
                    seen.insert(u.clone());
                    seen.insert(crate::url_base::asset_url(u).into_owned());
                }
            }
        }
        for url in &effective_head_cfg.package_host_functions_scripts {
            if url.is_empty() || !url.starts_with("/native_views/") {
                continue;
            }
            let resolved = crate::url_base::asset_url(url).into_owned();
            if seen.contains(url) || seen.contains(&resolved) {
                continue;
            }
            let escaped = html_escape_cow(&resolved);
            let escaped_raw = html_escape_cow(url);
            let attr_resolved = format!("src=\"{escaped}\"");
            let attr_raw = format!("src=\"{escaped_raw}\"");
            if chunk1.contains(&attr_resolved) || chunk1.contains(&attr_raw) {
                seen.insert(url.clone());
                seen.insert(resolved);
                continue;
            }
            package_host_functions_tags.push_str("<script src=\"");
            package_host_functions_tags.push_str(&escaped);
            package_host_functions_tags.push_str("\" defer></script>\n");
            seen.insert(url.clone());
            seen.insert(resolved);
        }
    }
    let host_functions_tag = match effective_head_cfg.host_functions_script.as_deref() {
        Some(url) if is_standalone_page && !url.is_empty() => {
            format!(
                "<script type=\"module\" src=\"{}\"></script>\n",
                html_escape_cow(&crate::url_base::asset_url(url))
            )
        }
        _ => String::new(),
    };
    // The app's credential policy (STATE_SEMANTICS.md §22), for full pages only: a sandbox
    // frame's requests never carry credentials.
    let auth_tag = match effective_head_cfg.auth_policy_json.as_deref() {
        Some(json) if is_standalone_page && !json.is_empty() => format!(
            "<script id=\"{ID_AUTH}\" type=\"application/json\">{}</script>\n",
            json.replace('<', "\\u003c")
        ),
        _ => String::new(),
    };
    // The app's media policy (STATE_SEMANTICS.md §23), for full pages only: a sandbox frame's
    // media never owns the session.
    let media_tag = match effective_head_cfg.media_policy_json.as_deref() {
        Some(json) if is_standalone_page && !json.is_empty() => format!(
            "<script id=\"{ID_MEDIA}\" type=\"application/json\">{}</script>\n",
            json.replace('<', "\\u003c")
        ),
        _ => String::new(),
    };
    // The app's notifications policy (STATE_SEMANTICS.md §25), for full pages only: a sandbox
    // frame never registers push subscriptions or handles notifications.
    let notifications_tag = match effective_head_cfg.notifications_policy_json.as_deref() {
        Some(json) if is_standalone_page && !json.is_empty() => format!(
            "<script id=\"{ID_NOTIFICATIONS}\" type=\"application/json\">{}</script>\n",
            json.replace('<', "\\u003c")
        ),
        _ => String::new(),
    };
    let bundle_url_tag = match effective_head_cfg.bundle_url.as_deref() {
        Some(url) if is_standalone_page && !url.is_empty() => format!(
            "<script id=\"{}\" type=\"application/json\">{}</script>\n",
            aether_common::constants::ID_BUNDLE_URL,
            crate::js::quote(&crate::url_base::asset_url(url)).replace('<', "\\u003c")
        ),
        _ => String::new(),
    };
    // The app's web offline options, for full pages only: a sandbox frame never registers a
    // Service Worker.
    let offline_config_tag = match effective_head_cfg.offline_config_json.as_deref() {
        Some(json) if is_standalone_page && !json.is_empty() => format!(
            "<script id=\"{}\" type=\"application/json\">{}</script>\n",
            aether_common::constants::ID_OFFLINE_CONFIG,
            json.replace('<', "\\u003c")
        ),
        _ => String::new(),
    };
    let chunk2_engine = format!(
        r#"<script id="{id_state}" type="application/json">{state_json}</script>
{system_tag}{companion_scripts}{auth_tag}{media_tag}{notifications_tag}{bundle_url_tag}{offline_config_tag}{aether_manifest_tag}{runtime_tag}{package_host_functions_tags}{host_functions_tag}{route_code_tags}{offline_tag}{resources_tag}
{boot_tag}"#,
        id_state = ID_STATE,
        system_tag = system_tag,
        companion_scripts = companion_scripts,
        auth_tag = auth_tag,
        media_tag = media_tag,
        notifications_tag = notifications_tag,
        bundle_url_tag = bundle_url_tag,
        offline_config_tag = offline_config_tag,
        aether_manifest_tag = artifacts.lfh_manifest_tag,
        runtime_tag = runtime_tag,
        package_host_functions_tags = package_host_functions_tags,
        host_functions_tag = host_functions_tag,
        route_code_tags = route_code_tags,
        offline_tag = artifacts.offline_tag,
        resources_tag = artifacts.resources_tag,
        boot_tag = boot_tag,
        state_json = merged_state_str
    );

    (chunk1, chunk2_engine, deferred_html_chunks, chunk2_tail.to_string())
}

pub fn build_aether_full_html_from_artifacts(
    artifacts: &CanonicalLayoutArtifacts,
    route: &str,
    css_content: &str,
    css_hash: &str,
    initial_state_json: &str,
    theme: Option<&str>,
    site_url: Option<&str>,
) -> String {
    build_aether_full_html_from_artifacts_with_config(
        artifacts,
        route,
        css_content,
        css_hash,
        initial_state_json,
        theme,
        site_url,
        None,
        None,
        true,
    )
}

pub fn build_aether_full_html_from_artifacts_with_config(
    artifacts: &CanonicalLayoutArtifacts,
    _route: &str,
    css_content: &str,
    css_hash: &str,
    initial_state_json: &str,
    theme: Option<&str>,
    site_url: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
) -> String {
    build_aether_full_html_from_artifacts_full(
        artifacts,
        _route,
        css_content,
        css_hash,
        initial_state_json,
        theme,
        site_url,
        framework_styles,
        None,
        web_head,
        compression_dictionary,
    )
}

pub fn build_aether_full_html_from_artifacts_full(
    artifacts: &CanonicalLayoutArtifacts,
    _route: &str,
    css_content: &str,
    css_hash: &str,
    initial_state_json: &str,
    theme: Option<&str>,
    site_url: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
) -> String {
    build_aether_full_html_with_runtime(
        artifacts,
        css_content,
        css_hash,
        initial_state_json,
        theme,
        site_url,
        framework_styles,
        framework_scripts,
        web_head,
        compression_dictionary,
        None,
    )
}

/// [`build_aether_full_html_from_artifacts_full`] with an explicit runtime
/// (`(code, hash)`, e.g. Aether Studio's); `None` is the compiled-in one.
#[allow(clippy::too_many_arguments)]
pub fn build_aether_full_html_with_runtime(
    artifacts: &CanonicalLayoutArtifacts,
    css_content: &str,
    css_hash: &str,
    initial_state_json: &str,
    theme: Option<&str>,
    site_url: Option<&str>,
    framework_styles: Option<&crate::css::FrameworkStylesConfig>,
    framework_scripts: Option<&crate::css::FrameworkScriptsConfig>,
    web_head: Option<&WebHeadConfig>,
    compression_dictionary: bool,
    runtime: Option<(&str, &str)>,
) -> String {
    let is_standalone = !artifacts.embedded;
    let (chunk1, chunk2_engine, deferred_html_chunks, chunk2_tail) =
        build_aether_html_chunks_from_artifacts_full(
            artifacts,
            css_content,
            css_hash,
            initial_state_json,
            None,
            is_standalone,
            theme,
            None,
            None,
            runtime.map(|(js, _)| js),
            runtime.map(|(_, hash)| hash),
            false,
            site_url,
            None,
            framework_styles,
            framework_scripts,
            web_head,
            compression_dictionary,
        );
    let mut full = chunk1;
    full.push_str(&chunk2_engine);
    if !deferred_html_chunks.is_empty() {
        full.push('\n');
        full.push_str(&deferred_html_chunks.join("\n"));
    }
    full.push_str(&chunk2_tail);
    full
}
