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

//! Server-side fallback transcoder from native Aether `.pb`
//! (`application/x-aether-pb;profile=mcp-app`) to a self-contained HTML MCP App document
//! (`text/html;profile=mcp-app`).
//!
//! When an upstream MCP server ships only a `.pb` screen (without a companion
//! HTML bundle) and the host client requests `accept=html`, the server renders
//! the screen via [`aether_web_ssr`], inlines the framework stylesheet, runtime
//! bundle, required built-in plugins, and `mcp_app_guest` bridge, injects
//! `window.__AE_MCP_APP__=true;`, and updates the `<meta http-equiv="Content-Security-Policy">`
//! tag with SHA-256 hashes of every executable inline `<script>` plus sanitized
//! `_meta.ui.csp` `resourceDomains` and `baseUriDomains`.

use std::sync::OnceLock;

use axum::http::StatusCode;

use super::meta::UiMeta;
use super::McpAppError;

const MCP_FLAG_SCRIPT_TAG: &str = "<script>window.__AE_MCP_APP__=true;</script>";

struct GlobalWebBundle {
    css_content: String,
    css_hash: String,
    frozen_registry: aether_web_ssr::FrozenAtomicRegistry,
}

fn global_web_bundle() -> &'static GlobalWebBundle {
    static BUNDLE: OnceLock<GlobalWebBundle> = OnceLock::new();
    BUNDLE.get_or_init(|| {
        let tokens_json = aether_web_ssr::get_aether_tokens_json();
        let tokens_css = build_default_tokens_css(tokens_json);
        let mut registry =
            aether_web_ssr::AtomicStyleRegistry::new(aether_web_ssr::CompilationMode::Production);
        registry.from_tokens_json(tokens_json);
        let (css_content, css_hash) =
            aether_web_ssr::css::generate_global_app_stylesheet_with_registry(
                &[],
                None,
                Some(&tokens_css),
                &registry,
            );
        let frozen_registry = registry.freeze();
        GlobalWebBundle { css_content, css_hash, frozen_registry }
    })
}

fn collect_token_vars(
    val: &serde_json::Value,
    path: &mut Vec<String>,
    light: &mut String,
    dark: &mut String,
) {
    let Some(obj) = val.as_object() else { return };
    if let Some(raw_val) = obj.get("$value") {
        let var_name = format!("--{}", path.join("-"));
        if let Some(s) = token_scalar_css(raw_val) {
            light.push_str("  ");
            light.push_str(&var_name);
            light.push_str(": ");
            light.push_str(&s);
            light.push_str(";\n");
        }
        if let Some(dark_val) = obj
            .get("$extensions")
            .and_then(|e| e.get("mode"))
            .and_then(|m| m.get("dark"))
            .and_then(token_scalar_css)
        {
            dark.push_str("  ");
            dark.push_str(&var_name);
            dark.push_str(": ");
            dark.push_str(&dark_val);
            dark.push_str(";\n");
        }
        return;
    }
    for (k, sub) in obj {
        if k.starts_with('$') {
            continue;
        }
        path.push(k.clone());
        collect_token_vars(sub, path, light, dark);
        path.pop();
    }
}

fn token_scalar_css(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn build_default_tokens_css(tokens_json: &str) -> String {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(tokens_json) else {
        return String::new();
    };
    let mut light = String::new();
    let mut dark = String::new();
    collect_token_vars(&parsed, &mut Vec::new(), &mut light, &mut dark);
    let mut out = String::new();
    if !light.is_empty() {
        out.push_str(":root, .theme-light, [data-theme=\"light\"] {\n");
        out.push_str(&light);
        out.push_str("}\n");
    }
    if !dark.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(".theme-dark, [data-theme=\"dark\"] {\n");
        out.push_str(&dark);
        out.push_str("}\n");
    }
    out
}

fn escape_inline_style(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes.len() >= i + 7
            && bytes[i + 1..i + 7].eq_ignore_ascii_case(b"/style")
        {
            let buf = out.get_or_insert_with(|| String::with_capacity(css.len() + 8));
            buf.push_str(&css[copied..=i]);
            buf.push('\\');
            copied = i + 1;
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&css[copied..]);
            buf
        }
        None => css.to_string(),
    }
}

/// Transcodes a serialized `LayoutResponse` or `UIScreen` (`.pb`) into a
/// self-contained `text/html;profile=mcp-app` document.
pub fn transcode_pb_to_mcp_app_html(
    pb_bytes: &[u8],
    meta: &UiMeta,
    is_trusted: bool,
) -> Result<Vec<u8>, McpAppError> {
    let bundle = global_web_bundle();
    let mut artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
        pb_bytes,
        "/_mcp_app",
        "",
        &bundle.css_hash,
        "{}",
        false,
        &bundle.frozen_registry,
        is_trusted,
    )
    .map_err(|e| {
        McpAppError::new(
            StatusCode::BAD_GATEWAY,
            "format",
            format!("failed to transcode `.pb` MCP App resource to HTML: {e}"),
        )
    })?;

    let mut combined_css = bundle.css_content.clone();
    for url in &artifacts.route_style_urls {
        if url.contains("aether-camera") {
            combined_css.push('\n');
            combined_css.push_str(aether_web_assets::EMBEDDED_AETHER_CAMERA_CSS);
        } else if url.contains("aether-lightbox") {
            combined_css.push('\n');
            combined_css.push_str(aether_web_assets::EMBEDDED_AETHER_LIGHTBOX_CSS);
        }
    }
    artifacts.route_style_urls.clear();
    artifacts.script_urls = None;

    let safe_css = escape_inline_style(&combined_css);
    let escaped_runtime =
        aether_web_ssr::js::escape_inline_script(aether_web_assets::EMBEDDED_PREVIEW_RUNTIME_JS);
    let styles_cfg = aether_web_ssr::FrameworkStylesConfig {
        inline: aether_web_ssr::StyleInlineStrategy::Always,
        docs: Some(false),
        ..Default::default()
    };
    let scripts_cfg = aether_web_ssr::FrameworkScriptsConfig {
        inline: aether_web_ssr::ScriptInlineStrategy::Always,
    };
    let head_cfg = aether_web_ssr::WebHeadConfig {
        open_graph: false,
        twitter: false,
        canonical: false,
        favicons: false,
        ..Default::default()
    };

    let (chunk1_head, chunk2_engine, deferred, chunk4_tail) =
        aether_web_ssr::web::build_aether_html_chunks_from_artifacts_with_options(
            &artifacts,
            &safe_css,
            &bundle.css_hash,
            "{}",
            None,
            true,
            None,
            None,
            None,
            Some(escaped_runtime.as_ref()),
            None,
            false,
            None,
            None,
            Some(&styles_cfg),
            Some(&scripts_cfg),
            Some(&head_cfg),
            false,
            true,
        );

    let mut full_html =
        String::with_capacity(chunk1_head.len() + chunk2_engine.len() + chunk4_tail.len() + 8192);
    full_html.push_str(&chunk1_head);
    full_html.push_str(&chunk2_engine);
    for frag in &deferred {
        full_html.push_str(frag);
    }
    full_html.push_str(&chunk4_tail);

    // 1. Insert `window.__AE_MCP_APP__=true;` right after the `<meta>` CSP tag so
    // it executes before the runtime and plugins.
    let old_policy = aether_web_ssr::csp::policy_from_meta(&full_html).ok_or_else(|| {
        McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "format",
            "transcoded MCP App HTML is missing its Content-Security-Policy meta tag",
        )
    })?;
    let old_meta_tag = aether_web_ssr::csp::meta_tag(&old_policy);
    if !full_html.contains(&old_meta_tag) {
        return Err(McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "format",
            "transcoded MCP App HTML Content-Security-Policy meta tag could not be located",
        ));
    }
    full_html =
        full_html.replacen(&old_meta_tag, &format!("{old_meta_tag}\n  {MCP_FLAG_SCRIPT_TAG}"), 1);

    // 2. Inline required built-in plugins (in canonical plugin order) plus `mcp_app_guest`
    // immediately before `<script type="module" id="__AE_BOOT__"`.
    let mut plugin_names: Vec<String> = artifacts.required_plugins.iter().cloned().collect();
    plugin_names.sort_by(|a, b| {
        aether_web_ssr::web::plugin_order_rank(a)
            .cmp(&aether_web_ssr::web::plugin_order_rank(b))
            .then_with(|| a.cmp(b))
    });
    let mut plugin_tags = String::new();
    for name in &plugin_names {
        if let Some((code, _)) =
            aether_web_assets::get_embedded_web_asset(&format!("plugins/{name}.js"))
        {
            let escaped = aether_web_ssr::js::escape_inline_script(code);
            plugin_tags.push_str(&format!(
                "<script type=\"module\" ae-mcp-plugin=\"{name}\">\n{escaped}\n</script>\n"
            ));
        }
    }
    let escaped_guest =
        aether_web_ssr::js::escape_inline_script(aether_web_assets::EMBEDDED_MCP_APP_GUEST_JS);
    plugin_tags.push_str(&format!(
        "<script type=\"module\" ae-mcp-plugin=\"mcp_app_guest\">\n{escaped_guest}\n</script>\n"
    ));

    const BOOT_MARKER: &str = "<script type=\"module\" id=\"__AE_BOOT__\">";
    if !full_html.contains(BOOT_MARKER) {
        return Err(McpAppError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "format",
            "transcoded MCP App HTML is missing `__AE_BOOT__`",
        ));
    }
    full_html = full_html.replacen(BOOT_MARKER, &format!("{plugin_tags}{BOOT_MARKER}"), 1);

    // 3. Recompute `<meta http-equiv="Content-Security-Policy">` over all executable
    // inline scripts now in the document plus `_meta.ui.csp` resource/base-uri domains.
    let hashes = aether_web_ssr::csp::script_hash_sources(&full_html);
    let mut script_src = String::from("script-src 'self'");
    for h in &hashes {
        script_src.push(' ');
        script_src.push_str(h);
    }
    for domain in &meta.resource_domains {
        script_src.push(' ');
        script_src.push_str(domain);
    }
    let base_uri = if meta.base_uri_domains.is_empty() {
        "base-uri 'none'".to_string()
    } else {
        format!("base-uri {}", meta.base_uri_domains.join(" "))
    };
    let new_policy = format!(
        "{script_src}; {worker_src}; object-src 'none'; {base_uri}; require-trusted-types-for 'script'; trusted-types {tt}",
        worker_src = aether_web_ssr::csp::WORKER_SRC,
        tt = aether_web_ssr::csp::TRUSTED_TYPES_POLICY,
    );
    let new_meta_tag = aether_web_ssr::csp::meta_tag(&new_policy);
    full_html = full_html.replacen(&old_meta_tag, &new_meta_tag, 1);

    Ok(full_html.into_bytes())
}
