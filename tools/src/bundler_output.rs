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

//! Writing `dist/`: the route file walk, route scripts, host functions, raw assets, SDK runtimes,
//! the Brotli dictionary, app icons, the sitemap and the build summary.

use super::*;

/// Removes `path` if it is a route payload from a bundler that still wrote
/// `dist/<route>.json` (a JSON object carrying `html_content`).
pub(super) fn remove_legacy_route_json(path: &Path) {
    let Ok(text) = fs::read_to_string(path) else { return };
    let is_route_payload = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .is_some_and(|v| v.get("html_content").is_some());
    if is_route_payload {
        let _ = fs::remove_file(path);
    }
}

/// The offline routes-manifest entry for a route: references to its HTML page
/// and scripts (by URL and content hash), never the content itself.
pub(super) fn offline_route_entry(route: &str, item: &ProcessedRouteOutput) -> serde_json::Value {
    let mut entry = serde_json::json!({
        "route": route,
        "lfh": item.hash_key,
        "html": route,
        "style_hash": item.effective_css_hash,
        "offline_mode": item.effective_offline_mode,
        "is_trusted": item.is_trusted,
        "trusted": item.is_trusted,
    });
    if !item.route_script_url.is_empty() {
        entry["route_script"] = serde_json::json!(item.route_script_url);
    }
    if let Some(ref url) = item.sandbox_script_url {
        entry["sandbox_script"] = serde_json::json!(url);
    }
    let seeds = offline_seed_resources(&item.pb_bytes);
    if !seeds.is_empty() {
        entry["seed_resources"] = serde_json::Value::Array(seeds);
    }
    entry
}

/// The resources of a route's screen the offline plugin may fetch ahead of a
/// first visit (`{id, url, persist_mode}`): those with a static `fetchUrl`
/// that persist to disk (`persist: "localStorage" | "indexedDB"`). Skipped:
/// dynamic URLs (`fetch_url_expr`), gated ones (`enabled_expr`, which only the
/// live page can evaluate) and append (infinite-scroll) resources, whose
/// bodies are never cached. The runtime stores each body under the key the
/// resources plugin reads (`<id>::<url>`).
pub(super) fn offline_seed_resources(pb_bytes: &[u8]) -> Vec<serde_json::Value> {
    let Ok(screen) = aether_web_ssr::parse_upb_screen_from_bytes(pb_bytes) else {
        return Vec::new();
    };
    let mut seeds = Vec::new();
    for r in screen.resources().iter() {
        let id = r.id().to_str().unwrap_or("");
        let url = r.fetch_url().to_str().unwrap_or("");
        if id.is_empty()
            || url.is_empty()
            || r.has_enabled_expr()
            || !r.append_key().to_str().unwrap_or("").is_empty()
        {
            continue;
        }
        let mode = r.persist_mode();
        if mode != layout_rust_proto::PersistStorageMode::PersistKeyValue
            && mode != layout_rust_proto::PersistStorageMode::PersistDatabase
        {
            continue;
        }
        let mode: i32 = mode.into();
        seeds.push(serde_json::json!({ "id": id, "url": url, "persist_mode": mode }));
    }
    seeds
}

/// Writes (or completes) `dist/site.webmanifest` for an app with `offline.pwa`, which full
/// pages link so the app can be installed. The icon pipeline's manifest (from `icon.svg`) is
/// kept and given what installation needs and it lacks: `id`, `start_url` and `scope` (the
/// app's `base_path`, else `/`), `display` and the app's name. Without one, the icons the
/// build emitted are listed.
pub(super) fn write_web_app_manifest(
    dist_path: &Path,
    app_name: &str,
    base_path: &str,
    manifest_items: &mut Vec<ExportedItem>,
) {
    let path = dist_path.join("site.webmanifest");
    let mut manifest = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let root = if base_path.is_empty() { "/".to_string() } else { format!("{base_path}/") };
    let obj = manifest.as_object_mut().expect("manifest is an object");
    let name = if app_name.trim().is_empty() { "App" } else { app_name.trim() };
    obj.entry("name").or_insert_with(|| serde_json::json!(name));
    obj.entry("short_name").or_insert_with(|| serde_json::json!(name));
    obj.entry("id").or_insert_with(|| serde_json::json!(root));
    obj.entry("start_url").or_insert_with(|| serde_json::json!(root));
    obj.entry("scope").or_insert_with(|| serde_json::json!(root));
    obj.entry("display").or_insert_with(|| serde_json::json!("standalone"));
    if !obj.get("icons").is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
        let mut icons = Vec::new();
        for (file, sizes, mime) in [
            ("favicon.svg", "any", "image/svg+xml"),
            ("icon-192.png", "192x192", "image/png"),
            ("icon-512.png", "512x512", "image/png"),
            ("icon.png", "512x512", "image/png"),
        ] {
            if dist_path.join(file).is_file() {
                icons.push(
                    serde_json::json!({"src": format!("/{file}"), "sizes": sizes, "type": mime}),
                );
            }
        }
        obj.insert("icons".to_string(), serde_json::Value::Array(icons));
    }
    let text = serde_json::to_string_pretty(&manifest).unwrap_or_default();
    if fs::write(&path, text).is_err() {
        eprintln!("⚠️  [Bundler] Could not write {}", path.display());
        return;
    }
    if !manifest_items.iter().any(|i| i.route == "/site.webmanifest") {
        manifest_items.push(ExportedItem {
            route: "/site.webmanifest".to_string(),
            has_mobile_pb: false,
            has_web_json: true,
            has_web_html: false,
            hash_key: "site.webmanifest (Web App Manifest)".to_string(),
        });
    }
}

/// The app-wide files every route needs, for the web bundle's `shell_assets`:
/// what an offline cold start must have cached besides the routes themselves.
/// All script and style URLs are content-hashed; the icons are the ones
/// [`write_app_icons`] wrote.
pub(super) fn web_shell_assets(
    runtime_js: &str,
    sandbox_runner_js: Option<&str>,
    global_css: &str,
    host_functions_js: Option<&str>,
    plugin_urls: &[String],
    manifest_items: &[ExportedItem],
) -> serde_json::Value {
    const ICON_ROUTES: [&str; 7] = [
        "/favicon.svg",
        "/favicon.ico",
        "/apple-touch-icon.png",
        "/icon.png",
        "/icon-192.png",
        "/icon-512.png",
        "/site.webmanifest",
    ];
    let mut icons: Vec<&str> = Vec::new();
    for item in manifest_items {
        let route = item.route.as_str();
        if ICON_ROUTES.contains(&route) && !icons.contains(&route) {
            icons.push(route);
        }
    }
    let mut plugins: Vec<&str> = plugin_urls.iter().map(String::as_str).collect();
    // App plugins (`web.custom_plugins`) are listed with their hashed URL too.
    for item in manifest_items {
        let route = item.route.as_str();
        let is_hashed_plugin = route.contains("/plugins/")
            && route.ends_with(".js")
            && route.rsplit('/').next().is_some_and(|f| f.matches('.').count() >= 2);
        if is_hashed_plugin {
            plugins.push(route);
        }
    }
    plugins.sort_unstable();
    plugins.dedup();
    let mut shell = serde_json::json!({
        "runtime_js": runtime_js,
        "global_css": global_css,
        "plugins": plugins,
        "icons": icons,
    });
    if let Some(url) = sandbox_runner_js {
        shell["sandbox_runner_js"] = serde_json::json!(url);
    }
    if let Some(url) = host_functions_js.filter(|u| !u.is_empty()) {
        shell["host_functions_js"] = serde_json::json!(url);
    }
    shell
}

/// Writes a route's page script (and sandbox script, if any) under
/// `routes_dir` as `<stem>.<hash>.js` / `<stem>.<hash>.sandbox.js`, and removes
/// that route's scripts from earlier builds so the directory holds exactly the
/// current hashes. Returns the paths written.
pub(super) fn write_route_scripts(
    routes_dir: &Path,
    route: &str,
    scripts: &aether_web_ssr::RouteScripts,
) -> Vec<String> {
    let mut written = Vec::new();
    let Some(stem) = aether_web_ssr::route_script_stem(route) else {
        return written;
    };
    let stem_path = routes_dir.join(&stem);
    let (Some(dir), Some(base)) =
        (stem_path.parent(), stem_path.file_name().and_then(|b| b.to_str()))
    else {
        return written;
    };
    let _ = fs::create_dir_all(dir);
    let mut keep = std::collections::HashSet::new();
    for (rel, text) in [
        (scripts.page_path(route), Some(scripts.page_js.as_str())),
        (scripts.sandbox_path(route), scripts.sandbox_js.as_deref()),
    ] {
        if let (Some(rel), Some(text)) = (rel, text) {
            let path = routes_dir.join(&rel);
            if fs::write(&path, text).is_ok() {
                keep.insert(path.clone());
                written.push(path.to_string_lossy().to_string());
            }
        }
    }
    // `<base>.<8 hex>.js` and `<base>.<8 hex>.sandbox.js` from earlier builds.
    let prefix = format!("{base}.");
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let Some(rest) = name.strip_prefix(&prefix) else { continue };
            let hash = rest.strip_suffix(".sandbox.js").or_else(|| rest.strip_suffix(".js"));
            let is_ours =
                hash.is_some_and(|h| h.len() == 8 && h.bytes().all(|b| b.is_ascii_hexdigit()));
            if is_ours && !keep.contains(&path) {
                let _ = fs::remove_file(&path);
            }
        }
    }
    written
}

/// Writes a localized route's page/sandbox scripts under `routes_dir` without
/// deleting the default-locale route's script hashes for the same stem.
pub(super) fn write_additional_route_scripts(
    routes_dir: &Path,
    route: &str,
    scripts: &aether_web_ssr::RouteScripts,
) {
    let Some(stem) = aether_web_ssr::route_script_stem(route) else {
        return;
    };
    let stem_path = routes_dir.join(&stem);
    let Some(dir) = stem_path.parent() else {
        return;
    };
    let _ = fs::create_dir_all(dir);
    for (rel, text) in [
        (scripts.page_path(route), Some(scripts.page_js.as_str())),
        (scripts.sandbox_path(route), scripts.sandbox_js.as_deref()),
    ] {
        if let (Some(rel), Some(text)) = (rel, text) {
            let path = routes_dir.join(&rel);
            let _ = fs::write(&path, text);
        }
    }
}

/// `es-MX` → `["es-MX", "es"]`; tags outside `[A-Za-z0-9-]` yield nothing.
pub(super) fn locale_dir_candidates(locale: &str) -> Vec<String> {
    let tag = locale.trim().replace('_', "-");
    if tag.is_empty() || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Vec::new();
    }
    let mut out = vec![tag.clone()];
    if let Some((primary, _)) = tag.split_once('-') {
        if !primary.is_empty() {
            out.push(primary.to_string());
        }
    }
    out
}

pub(super) fn catalog_text_for_locale(
    bundle: &aether_i18n_catalog::CatalogBundle,
    locale: &str,
    key: &str,
) -> Option<String> {
    let msg = bundle.resolve_message(locale, key, false)?;
    let text = aether_common::format_message(
        &msg,
        &std::collections::BTreeMap::new(),
        locale,
        &aether_common::FallbackI18nValueFormatter,
    );
    (!text.is_empty()).then_some(text)
}

pub(super) fn build_doc_chrome(
    bundle: &aether_i18n_catalog::CatalogBundle,
    locale: &str,
) -> aether_md_compiler::DocChrome {
    let mut strings = std::collections::BTreeMap::new();
    for (key, _) in aether_md_compiler::DOC_CHROME_KEYS {
        if let Some(text) = catalog_text_for_locale(bundle, locale, key) {
            strings.insert((*key).to_string(), text);
        }
    }
    aether_md_compiler::DocChrome {
        locale: locale.trim().to_string(),
        strings,
        ..aether_md_compiler::DocChrome::default()
    }
}

pub(super) fn build_localized_docs_manifest(
    src_path: &Path,
    app_config: &AppConfigSettings,
    bundle: &aether_i18n_catalog::CatalogBundle,
    locale: &str,
) -> Option<DocsManifest> {
    let mount = app_config.markdown_mounts.first()?;
    let mount_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs");
    let label = |key: &str| catalog_text_for_locale(bundle, locale, key);
    Some(aether_md_compiler::build_docs_manifest_localized(
        mount,
        &src_path.join(mount_dir),
        &app_config.app_name,
        Some(locale),
        &label,
    ))
}

/// The supported locales the Markdown page at `default_md_path` exists in
/// (the default locale plus each locale with a translation file).
pub(super) fn markdown_page_locales_for_file(
    default_md_path: &Path,
    app_config: &AppConfigSettings,
) -> Option<Vec<String>> {
    if app_config.supported_locales.len() < 2 {
        return None;
    }
    let dir = default_md_path.parent()?;
    let file_name = default_md_path.file_name()?.to_str()?;
    let default_primary = app_config
        .default_locale
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let locales = app_config
        .supported_locales
        .iter()
        .filter(|loc| {
            let primary = loc.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
            primary == default_primary
                || locale_dir_candidates(loc).iter().any(|tag| {
                    aether_md_compiler::localized_doc_path(dir, tag, file_name).is_some()
                })
        })
        .cloned()
        .collect();
    Some(locales)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_localized_route_artifacts(
    locale: &str,
    item: &ProcessedRouteOutput,
    loc_screen: &layout_rust_proto::UIScreen,
    loc_pb_bytes: &[u8],
    dist_path: &Path,
    app_config: &AppConfigSettings,
    global_css_hash: &str,
    global_style_url: &str,
    global_css_content: &str,
    app_style_table_hash: &str,
    token_hash: Option<&str>,
    multi_tokens: Option<&MultiplatformTokensInfo>,
    frozen_registry: &aether_web_ssr::css::FrozenAtomicRegistry,
    is_md: bool,
) {
    let Ok(rel_html) = Path::new(&item.target_html).strip_prefix(dist_path) else {
        return;
    };
    let Ok(rel_pb) = Path::new(&item.target_pb).strip_prefix(dist_path) else {
        return;
    };
    let loc_target_html = dist_path.join(locale).join(rel_html);
    let loc_target_pb = dist_path.join(locale).join(rel_pb);
    if let Some(parent) = loc_target_html.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Some(parent) = loc_target_pb.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let is_development = !is_production_build();
    let dir_str = match loc_screen.layout_direction() {
        layout_rust_proto::LayoutDirection::Ltr => "ltr",
        layout_rust_proto::LayoutDirection::Rtl => "rtl",
        _ => aether_common::locale_direction::direction_for_tag(locale).as_str(),
    };

    let mut initial_state_val: serde_json::Value =
        serde_json::from_str(&aether_web_ssr::extract_upb_screen_initial_state_json(loc_screen))
            .unwrap_or_else(|_| serde_json::json!({}));
    if let Some(obj) = initial_state_val.as_object_mut() {
        let default_theme =
            obj.get("sys.theme").and_then(|v| v.as_str()).unwrap_or("light").to_string();
        let mut sys_map = obj.get("sys").and_then(|s| s.as_object()).cloned().unwrap_or_default();
        sys_map.entry("theme").or_insert_with(|| serde_json::json!(default_theme));
        sys_map.insert("platform".to_string(), serde_json::json!("web"));
        sys_map.insert("scale".to_string(), serde_json::json!("1.0"));
        sys_map.insert("locale".to_string(), serde_json::json!(locale));
        sys_map.insert("dir".to_string(), serde_json::json!(dir_str));
        obj.insert("sys".to_string(), serde_json::Value::Object(sys_map));
        obj.remove("diagnostics");
    }
    let initial_state_json =
        serde_json::to_string(&initial_state_val).unwrap_or_else(|_| "{}".to_string());

    let pub_route = if let Some(ref pub_r) = item.doc_public_route {
        pub_r.as_str()
    } else {
        item.route_key_clean.as_str()
    };
    let is_trusted = item.is_trusted;

    let Ok(mut artifacts) = aether_web_ssr::transcode_upb_screen_direct_with_trust(
        loc_screen,
        pub_route,
        global_style_url,
        global_css_hash,
        &initial_state_json,
        is_development,
        frozen_registry,
        is_trusted,
    ) else {
        return;
    };

    let locale_suffix = format!("_{locale}");
    if !artifacts.lfh.is_empty() && !artifacts.lfh.ends_with(&locale_suffix) {
        artifacts.lfh = format!("{}{locale_suffix}", artifacts.lfh);
    }
    artifacts.is_trusted = is_trusted;
    artifacts.allowed_rpcs = app_config.allowed_rpcs.clone();
    artifacts.prefetch = Some(app_config.prefetch.clone());
    let trusted_attr_check = format!("{}=", aether_web_ssr::ATTR_TRUSTED);
    if is_trusted && !artifacts.shell_root_html.contains(&trusted_attr_check) {
        let root_id_double = format!(r#"id="{}""#, aether_web_ssr::ID_ROOT);
        let root_id_single = format!(r#"id='{}'"#, aether_web_ssr::ID_ROOT);
        let trusted_injection = format!(r#" {}="true""#, aether_web_ssr::ATTR_TRUSTED);
        if let Some(idx) = artifacts.shell_root_html.find(&root_id_double) {
            let insert_at = idx + root_id_double.len();
            artifacts.shell_root_html.insert_str(insert_at, &trusted_injection);
            aether_web_ssr::web::shift_slots_after(
                &mut artifacts.state_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
            aether_web_ssr::web::shift_repeater_slots_after(
                &mut artifacts.repeater_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
        } else if let Some(idx) = artifacts.shell_root_html.find(&root_id_single) {
            let insert_at = idx + root_id_single.len();
            artifacts.shell_root_html.insert_str(insert_at, &trusted_injection);
            aether_web_ssr::web::shift_slots_after(
                &mut artifacts.state_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
            aether_web_ssr::web::shift_repeater_slots_after(
                &mut artifacts.repeater_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
        }
    }

    let mut layout_resp = LayoutResponse::new();
    layout_resp.set_lfh(artifacts.lfh.clone());
    layout_resp.set_visual_tree(aether_styles::native_wire_bytes(loc_pb_bytes));
    layout_resp.set_dynamic_state(initial_state_json.as_bytes());
    if let Some(ref mock_json) = item.mock_state_json {
        if let Ok(delta) =
            aether_literal_json::layout_state_delta(mock_json.as_bytes(), loc_pb_bytes)
        {
            aether_literal_json::merge_into_state_delta(&mut layout_resp, delta);
        }
    }
    layout_resp.set_styles_hash(if app_style_table_hash.is_empty() {
        global_css_hash
    } else {
        app_style_table_hash
    });
    layout_resp.set_protocol_epoch(aether_common::PROTOCOL_EPOCH);
    layout_resp.set_is_trusted(is_trusted);
    app_config.stamp_url_base(&mut layout_resp);
    layout_resp.set_locale(locale.to_string());
    layout_resp.set_layout_direction(if dir_str == "rtl" {
        layout_rust_proto::LayoutDirection::Rtl
    } else {
        layout_rust_proto::LayoutDirection::Ltr
    });
    if !is_md {
        if let Some(th) = token_hash {
            layout_resp.set_tokens_hash(th.to_string());
        }
        if let Some(mt) = multi_tokens {
            let mut hashes = layout_resp.platform_tokens_hashes_mut();
            hashes.set_android(mt.android_hash.clone());
            hashes.set_ios(mt.ios_hash.clone());
            hashes.set_macos(mt.macos_hash.clone());
        }
    }
    let latest_icons_pb = dist_path.join(aether_common::native_assets::ICONS_DIR).join(
        aether_common::native_assets::icons_bundle_file_name(aether_common::native_assets::LATEST),
    );
    if let Ok(raw_ib) = fs::read(&latest_icons_pb) {
        if let Ok(ib) = layout_rust_proto::IconBundle::parse(&raw_ib) {
            if let Ok(ih) = ib.bundle_hash().to_str() {
                if !ih.is_empty() {
                    layout_resp.set_icon_bundle_hash(ih);
                }
            }
        }
    }
    if let Ok(final_pb_bytes) = layout_resp.serialize() {
        let _ = fs::write(&loc_target_pb, &*final_pb_bytes);
    }

    let site_url_opt =
        if app_config.site_url.is_empty() { None } else { Some(app_config.site_url.as_str()) };
    let css_to_embed = match app_config.framework_styles.inline {
        aether_web_ssr::css::StyleInlineStrategy::Always
        | aether_web_ssr::css::StyleInlineStrategy::Cold => {
            if is_md {
                ""
            } else {
                global_css_content
            }
        }
        aether_web_ssr::css::StyleInlineStrategy::Never => "",
    };
    let is_html_url_style =
        aether_common::route_url::UrlStyle::parse(&app_config.web_head.url_style)
            == aether_common::route_url::UrlStyle::Html;
    let html_state_owned = if is_html_url_style {
        item.mock_state_json
            .as_deref()
            .and_then(|m| merge_mock_state_into(&initial_state_val, m))
    } else {
        None
    };
    let html_state_val = html_state_owned.as_ref().unwrap_or(&initial_state_val);
    let html_state_json_owned =
        html_state_owned.as_ref().and_then(|v| serde_json::to_string(v).ok());
    let html_state_json = html_state_json_owned.as_deref().unwrap_or(&initial_state_json);
    let initial_theme_opt = html_state_val
        .get("sys")
        .and_then(|s| s.get("theme"))
        .and_then(|t| t.as_str())
        .or_else(|| html_state_val.get("sys.theme").and_then(|t| t.as_str()));
    let mut md_web_head;
    let effective_web_head = if is_md {
        md_web_head = app_config.web_head.clone();
        md_web_head.markdown_alternate = true;
        md_web_head.page_locales =
            markdown_page_locales_for_file(Path::new(&item.file_path), app_config);
        &md_web_head
    } else {
        &app_config.web_head
    };
    let full_html = aether_web_ssr::web::build_aether_full_html_with_runtime(
        &artifacts,
        css_to_embed,
        global_css_hash,
        html_state_json,
        initial_theme_opt,
        site_url_opt,
        Some(&app_config.framework_styles),
        Some(&app_config.framework_scripts),
        Some(effective_web_head),
        app_config.compression_dictionary,
        app_config.runtime_for_pages(),
    );
    let _ = fs::write(&loc_target_html, &full_html);
    write_additional_route_scripts(
        &dist_path.join(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX.trim_matches('/')),
        &artifacts.route,
        &artifacts.route_scripts,
    );
}

/// True for `<src>/<mount dir>/<locale>/<file>.md` when `<src>/<mount dir>/<file>.md`
/// exists and `<locale>` is shaped like a BCP-47 tag (`es`, `pt-BR`, `zh-Hant`).
pub(super) fn is_markdown_translation(
    path: &Path,
    mounts: &[serde_json::Value],
    src_path: &Path,
) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("md") {
        return false;
    }
    let (Some(locale_dir), Some(file_name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let Some(tag) = locale_dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let mut subtags = tag.split('-');
    let primary = subtags.next().unwrap_or("");
    let tag_shaped = (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_lowercase())
        && subtags
            .all(|s| (2..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()));
    if !tag_shaped {
        return false;
    }
    let Some(mount_dir) = locale_dir.parent() else {
        return false;
    };
    let is_mount = mounts.iter().any(|m| {
        let dir = m.get("dir").and_then(|d| d.as_str()).unwrap_or("docs").trim_start_matches('/');
        mount_dir == src_path.join(dir)
    });
    is_mount && mount_dir.join(file_name).is_file()
}

pub(super) fn collect_layout_files_recursive(
    base: &Path,
    current: &Path,
    out: &mut Vec<(PathBuf, String)>,
) -> Result<(), Box<dyn std::error::Error>> {
    if !current.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().unwrap().to_str().unwrap();
            let is_components_path = path.components().any(|c| c.as_os_str() == "components");
            if !name.starts_with('.')
                && !is_components_path
                && name != "node_modules"
                && name != "images"
                && name != "native_views"
                && name != HOST_FUNCTIONS_DIR
                && name != "plugins"
                && name != "client_versions"
                && name != "js"
                && name != "lib"
                && name != "assets"
                && name != "styles"
                && name != "vendor"
            {
                collect_layout_files_recursive(base, &path, out)?;
            }
        } else if path.is_file() {
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if aether_a2ui_compiler::is_a2ui_source(file_name) {
                let rel_path =
                    path.strip_prefix(base).unwrap().to_str().unwrap().replace('\\', "/");
                let route_str = aether_a2ui_compiler::strip_a2ui_extension(&rel_path).to_string();
                out.push((path, route_str));
                continue;
            }
            if let Some(ext) = path.extension() {
                if ext == "tsx"
                    || ext == "kts"
                    || ext == "kt"
                    || ext == "swift"
                    || ext == "dart"
                    || ext == "md"
                {
                    let file_name = path.file_name().unwrap().to_str().unwrap();
                    // Theme modifier extensions and shared non-screen tutorial chrome helpers
                    // are imported by sibling routes rather than shipped as standalone screens.
                    if matches!(
                        file_name,
                        "Theme.kt"
                            | "Global.kt"
                            | "global.kt"
                            | "TutorialTheme.kt"
                            | "tutorial_theme.kt"
                            | "TutorialHeader.kt"
                            | "Theme.swift"
                            | "Global.swift"
                            | "TutorialTheme.swift"
                            | "TutorialHeader.swift"
                            | "global.dart"
                            | "theme.dart"
                            | "tutorial_theme.dart"
                            | "tutorial_header.dart"
                    ) {
                        continue;
                    }
                    let rel_path = path.strip_prefix(base).unwrap();
                    let route_str =
                        rel_path.with_extension("").to_str().unwrap().replace('\\', "/");
                    out.push((path, route_str));
                }
            }
        }
    }
    Ok(())
}

/// The app's host functions (`src/host_functions/`, host_functions.md):
/// `android.kt` and `ios.swift` are staged into the harnesses by the
/// scaffolder, and `web.ts` is compiled to [`write_web_host_functions`]'s
/// script. None of it is a route or an asset.
pub(super) const HOST_FUNCTIONS_DIR: &str = "host_functions";

/// Compiles `src/host_functions/web.ts` (or `src/host_functions/web/index.ts`),
/// when the app has one, to `dist/_aether/scripts/host_functions.<hash>.js` and
/// returns its URL. Relative imports inside `src/` are bundled into the same
/// script. A file that cannot be shipped fails the build: a page whose host
/// functions silently went missing would fail only when a user taps.
pub(super) fn write_web_host_functions(
    src_root_dir: &Path,
    dist_path: &Path,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let host_dir = src_root_dir.join(HOST_FUNCTIONS_DIR);
    if host_dir.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        let src_probe =
            if src_root_dir.as_os_str().is_empty() { Path::new(".") } else { src_root_dir };
        match (fs::canonicalize(src_probe).ok(), fs::canonicalize(&host_dir).ok()) {
            (Some(rs), Some(rh)) if !rh.starts_with(&rs) => {
                return Err(format!(
                    "❌ {}: AE1061: host_functions directory escapes `src/` via symlink",
                    host_dir.display()
                )
                .into());
            }
            (None, Some(_)) => {
                return Err(format!(
                    "❌ {}: AE1061: cannot verify host_functions symlink confinement",
                    host_dir.display()
                )
                .into());
            }
            (_, None) => {
                return Err(format!(
                    "❌ {}: host_functions directory is a broken symlink",
                    host_dir.display()
                )
                .into());
            }
            _ => {}
        }
    }
    let web_file = host_dir.join("web.ts");
    let web_index = host_dir.join("web").join("index.ts");
    for candidate in [&web_file, &web_index] {
        if candidate.is_dir() {
            return Err(format!(
                "❌ {}: expected a file, found a directory",
                candidate.display()
            )
            .into());
        }
    }
    let has_entry = |p: &Path| {
        p.is_file() || p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
    };
    let has_file = has_entry(&web_file);
    let has_index = has_entry(&web_index);
    if has_file && has_index {
        return Err(format!(
            "❌ both {} and {} exist; keep only one web host functions entry point",
            web_file.display(),
            web_index.display()
        )
        .into());
    }
    let source_path = if has_file {
        web_file
    } else if has_index {
        web_index
    } else {
        return Ok(None);
    };
    let resolver = aether_compiler::DiskFileResolver;
    let js = aether_compiler::compile_web_host_functions_with_resolver(
        &source_path,
        src_root_dir,
        &resolver,
    )
    .map_err(|e| format!("❌ {}: {e}", source_path.display()))?;
    let name = format!("host_functions.{}.js", hash_bytes(js.as_bytes()));
    let scripts_dir = dist_path.join("_aether/scripts");
    fs::create_dir_all(&scripts_dir)?;
    // Drop earlier builds' copies so a deleted or renamed function is gone.
    if let Ok(entries) = fs::read_dir(&scripts_dir) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            if file.starts_with("host_functions.") && file.ends_with(".js") && file != name {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    fs::write(scripts_dir.join(&name), js)?;
    Ok(Some(format!("/_aether/scripts/{name}")))
}

/// Compiles each entry in `web.custom_plugins` (`aether_app_config.json`) to
/// `dist/<sdk_dir>/plugins/<stem>.js` and `dist/<sdk_dir>/plugins/<stem>.<hash>.js`,
/// and registers `<stem>` in `app_config.web_head.plugins` (`load: "lazy"`,
/// `preload: "eager"` by default) so full-page SSR emits its import-map entry
/// and `<link rel="modulepreload">` tag without requiring a duplicate entry in
/// `web.plugins`.
pub(super) fn write_web_custom_plugins(
    src_root_dir: &Path,
    dist_path: &Path,
    sdk_dir_rel: &str,
    app_config: &mut AppConfigSettings,
    manifest_items: &mut Vec<ExportedItem>,
) -> Result<(), Box<dyn std::error::Error>> {
    if app_config.custom_plugins.is_empty() {
        return Ok(());
    }
    let sdk_clean = sdk_dir_rel.trim_start_matches('/');
    let plugins_dist_dir = dist_path.join(sdk_clean).join("plugins");
    fs::create_dir_all(&plugins_dist_dir)?;
    let app_root = src_root_dir.parent().unwrap_or(src_root_dir);
    let raw_cfg: serde_json::Value =
        serde_json::from_str(&app_config.raw_config_content).unwrap_or(serde_json::Value::Null);
    let mut seen_stems: std::collections::HashSet<String> = std::collections::HashSet::new();

    for rel_entry in app_config.custom_plugins.clone() {
        let clean_rel = rel_entry.trim().trim_start_matches("./").trim_start_matches('/');
        let entry_path = Path::new(clean_rel);
        let stem = entry_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!("❌ web.custom_plugins entry '{}' has no valid file stem", rel_entry)
            })?;
        if !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(format!(
                "❌ web.custom_plugins entry '{}': plugin name '{}' must contain only ASCII letters, digits, '_' or '-'",
                rel_entry, stem
            )
            .into());
        }
        if aether_web_ssr::web::is_builtin_plugin(stem) {
            return Err(format!(
                "❌ web.custom_plugins entry '{}' collides with built-in web runtime plugin '{}'; rename the custom plugin file",
                rel_entry, stem
            )
            .into());
        }
        if !seen_stems.insert(stem.to_string()) {
            return Err(
                format!("❌ web.custom_plugins declares duplicate plugin name '{}'", stem).into()
            );
        }

        let candidates = [
            app_root.join(clean_rel),
            src_root_dir.join(clean_rel),
            src_root_dir.join(clean_rel.strip_prefix("src/").unwrap_or(clean_rel)),
            PathBuf::from(clean_rel),
        ];
        let Some(source_path) = candidates.into_iter().find(|p| p.is_file()) else {
            return Err(format!(
                "❌ web.custom_plugins entry '{}' not found (checked '{}' and '{}')",
                rel_entry,
                app_root.join(clean_rel).display(),
                src_root_dir.join(clean_rel).display()
            )
            .into());
        };

        let source = fs::read_to_string(&source_path)?;
        let js = aether_compiler::compile_web_custom_plugin(&source, &rel_entry)
            .map_err(|e| format!("❌ {}: {e}", source_path.display()))?;
        let p_hash = hash_bytes(js.as_bytes());
        let hashed_name = format!("{stem}.{p_hash}.js");
        let plain_name = format!("{stem}.js");
        if let Ok(entries) = fs::read_dir(&plugins_dist_dir) {
            let prefix = format!("{stem}.");
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname.starts_with(&prefix)
                    && fname.ends_with(".js")
                    && fname != hashed_name
                    && fname != plain_name
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        fs::write(plugins_dist_dir.join(&plain_name), &js)?;
        fs::write(plugins_dist_dir.join(&hashed_name), &js)?;

        let ptr_web = format!("/web/plugins/{stem}");
        let ptr_root = format!("/plugins/{stem}");
        let configured_val = raw_cfg.pointer(&ptr_web).or_else(|| raw_cfg.pointer(&ptr_root));
        let is_disabled = configured_val.is_some_and(|val| match val {
            serde_json::Value::Bool(b) => !*b,
            serde_json::Value::String(s) => matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "off" | "false" | "disabled" | "none" | ""
            ),
            serde_json::Value::Object(obj) => {
                obj.get("enabled").and_then(|v| v.as_bool()) == Some(false)
            }
            _ => false,
        });
        if !is_disabled {
            let preload_mode = configured_val
                .and_then(|val| {
                    val.as_str()
                        .or_else(|| val.get("preload").and_then(|p| p.as_str()))
                        .or_else(|| val.get("load").and_then(|l| l.as_str()))
                })
                .map(|s| match s.trim().to_ascii_lowercase().as_str() {
                    "lazy" | "auto" => "auto".to_string(),
                    "idle" | "never" => "never".to_string(),
                    _ => "eager".to_string(),
                })
                .unwrap_or_else(|| "eager".to_string());
            let entry = app_config.web_head.plugins.entry(stem.to_string()).or_insert_with(|| {
                aether_web_ssr::web::PluginDetails {
                    load: "lazy".to_string(),
                    preload: preload_mode.clone(),
                    imports: std::collections::BTreeMap::new(),
                    hash: Some(p_hash.clone()),
                }
            });
            entry.load = "lazy".to_string();
            if entry.preload.is_empty() {
                entry.preload = preload_mode;
            }
            entry.hash = Some(p_hash.clone());
            app_config.enabled_web_plugins.insert(stem.to_string());
        }

        manifest_items.push(ExportedItem {
            route: format!("/{sdk_clean}/plugins/{stem}.{p_hash}.js"),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: format!("{stem}.{p_hash}.js (Custom Plugin: {stem})"),
        });
    }
    Ok(())
}

fn process_file_asset(src_path: &Path, dst_path: &Path) {
    let file_name = src_path.file_name().unwrap_or_default().to_string_lossy();
    if file_name.ends_with(".tsx")
        || file_name.ends_with(".ts")
        || file_name.ends_with(".jsx")
        || file_name.ends_with(".kts")
        || file_name.ends_with(".kt")
        || file_name.ends_with(".swift")
        || file_name.ends_with(".dart")
        || file_name.ends_with(".md")
        || aether_a2ui_compiler::is_a2ui_source(&file_name)
        || file_name == "BUILD"
        || file_name == "BUILD.bazel"
    {
        return;
    }
    if file_name.ends_with(".html") {
        // Do not overwrite compiled SSR HTML output if a compiled route source exists at the same
        // stem
        if src_path.with_extension("tsx").exists()
            || src_path.with_extension("jsx").exists()
            || src_path.with_extension("kt").exists()
            || src_path.with_extension("kts").exists()
            || src_path.with_extension("swift").exists()
            || src_path.with_extension("dart").exists()
            || src_path.with_extension("md").exists()
            || src_path.with_extension("a2ui.json").exists()
            || src_path.with_extension("a2ui.jsonl").exists()
        {
            return;
        }
    }
    if let Some(parent) = dst_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if dst_path.exists() {
        if let Ok(meta) = fs::metadata(dst_path) {
            let mut perms = meta.permissions();
            perms.set_readonly(false);
            let _ = fs::set_permissions(dst_path, perms);
        }
        let _ = fs::remove_file(dst_path);
    }
    if let Err(e) = fs::copy(src_path, dst_path) {
        eprintln!(
            "⚠️  Failed to copy asset from '{}' to '{}': {}",
            src_path.display(),
            dst_path.display(),
            e
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dst_path, fs::Permissions::from_mode(0o644));
    }
}

pub(super) fn copy_raw_assets_recursive(
    src: &Path,
    dist: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if !src.exists() {
        return Ok(());
    }
    if let Ok(entries) = fs::read_dir(src) {
        for entry in entries.flatten() {
            let src_path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if src_path.is_dir() {
                // `host_functions/` is app code for the harnesses and the
                // compiled web script; its sources are not public assets.
                // `.well-known/` (Universal Links / Android App Links) is copied
                // into `dist/.well-known/` while hidden editor/cache dot-folders
                // are skipped.
                if name != "node_modules"
                    && name != HOST_FUNCTIONS_DIR
                    && (!name.starts_with('.') || name == ".well-known")
                {
                    let dist_folder = dist.join(&name);
                    let _ = copy_dir_all_recursive(&src_path, &dist_folder);
                }
            } else if src_path.is_file() {
                let dist_file = dist.join(&name);
                process_file_asset(&src_path, &dist_file);
            }
        }
    }
    Ok(())
}

fn copy_dir_all_recursive(src: &Path, dst: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();
        let dst_path = dst.join(&file_name);
        if src_path.is_dir() {
            if file_name != "node_modules"
                && (!file_name.starts_with('.') || file_name == ".well-known")
            {
                copy_dir_all_recursive(&src_path, &dst_path)?;
            }
        } else if src_path.is_file() {
            process_file_asset(&src_path, &dst_path);
        }
    }
    Ok(())
}

pub(super) fn sync_web_sdk_runtimes(sdk_dist_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut found_sdk_src: Option<PathBuf> = None;
    let abs_sdk_dist = if sdk_dist_dir.is_absolute() {
        sdk_dist_dir.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(sdk_dist_dir)
    };
    let mut curr = Some(abs_sdk_dist.as_path());
    while let Some(dir) = curr {
        let cand1 = dir.join("client/web/runtime/dist");
        if cand1.exists() && cand1.is_dir() {
            found_sdk_src = Some(cand1);
            break;
        }
        curr = dir.parent();
    }
    if let Some(sdk_src) = found_sdk_src {
        let _ = copy_dir_all_recursive(&sdk_src, sdk_dist_dir);
    }
    let stray_sdk_css = sdk_dist_dir.join("aether.css");
    if stray_sdk_css.exists() {
        let _ = fs::remove_file(stray_sdk_css);
    }
    let aether_latest_js = sdk_dist_dir.join("aether.latest.js");
    let aether_sdk_src = sdk_dist_dir.join("aether-web-sdk.js");
    if aether_sdk_src.exists() && aether_sdk_src.metadata().map(|m| m.len()).unwrap_or(0) > 0 {
        let _ = fs::copy(&aether_sdk_src, &aether_latest_js);
    }
    let mut builder_script: Option<PathBuf> = None;
    let mut proj_root: Option<PathBuf> = None;
    let mut curr_builder = Some(abs_sdk_dist.as_path());
    while let Some(dir) = curr_builder {
        let cand_script = dir.join("tools/build_app.py");
        if cand_script.exists() {
            builder_script = Some(cand_script);
            proj_root = Some(dir.to_path_buf());
            break;
        }
        curr_builder = dir.parent();
    }

    if let (Some(script), Some(root)) = (builder_script, proj_root) {
        let _ = std::process::Command::new("python3")
            .arg(&script)
            .env("AETHER_ROOT", &root)
            .current_dir(&root)
            .status();
    }

    // Remove any stale legacy custom files
    let _ = fs::remove_file(sdk_dist_dir.join("aether-custom.js"));
    let _ = fs::remove_file(sdk_dist_dir.join("aetherux-custom.js"));

    // Sync authoritative hashed bundle to aether.latest.js
    if let Ok(entries) = fs::read_dir(sdk_dist_dir) {
        let mut hashed_files: Vec<_> = entries
            .flatten()
            .filter(|e| {
                let fname = e.file_name().to_string_lossy().to_string();
                fname.starts_with("aether.")
                    && fname.ends_with(".js")
                    && fname != "aether.latest.js"
                    && fname != "aether.js"
            })
            .collect();
        hashed_files.sort_by_key(|e| e.metadata().map(|m| m.len()).unwrap_or(0));
        if let Some(best) = hashed_files.last() {
            let _ = fs::copy(best.path(), &aether_latest_js);
        }
    }

    // Ensure plugins in sdk_dist_dir/plugins have {name}.{hash}.js
    let plugins_dir = sdk_dist_dir.join("plugins");
    if plugins_dir.exists() {
        if let Ok(entries) = fs::read_dir(&plugins_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname.ends_with(".js") && fname.matches('.').count() == 1 {
                    if let Ok(bytes) = fs::read(&p) {
                        let h = hash_bytes(&bytes);
                        let stem = fname.strip_suffix(".js").unwrap_or(&fname);
                        let hashed_target = plugins_dir.join(format!("{}.{}.js", stem, h));
                        let _ = fs::write(&hashed_target, &bytes);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Copies `src/scripts/` and, given `--native-view-stager` (the hermetic Bazel
/// build, `aether_app_dist`), stages the app's native view packages' web files
/// into `dist/native_views/` (native_views/README.md §8). Outside Bazel,
/// `bin/aether build` stages them through build_app.py. A resolution or
/// client version failure fails the bundle.
pub(super) fn sync_compiled_scripts(
    src_dir: &Path,
    dist_dir: &Path,
    native_view_stager: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cand_src = src_dir.join("scripts");
    if cand_src.exists() && cand_src.is_dir() {
        let target_scripts_dir = dist_dir.join("scripts");
        let _ = copy_dir_all_recursive(&cand_src, &target_scripts_dir);
    }

    if let Some(stager) = native_view_stager {
        let app_root = src_dir.parent().unwrap_or(src_dir);
        let output = std::process::Command::new(stager)
            .arg("stage-web")
            .arg("--app")
            .arg(app_root)
            .arg("--dist")
            .arg(dist_dir)
            .output()?;
        print!("{}", String::from_utf8_lossy(&output.stdout));
        if !output.status.success() {
            return Err(format!(
                "native view staging failed:\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
    }

    let staged_views_dir = dist_dir.join("native_views");
    if let Ok(stamp_str) = fs::read_to_string(staged_views_dir.join("native_views.json")) {
        if let Ok(stamp_json) = serde_json::from_str::<serde_json::Value>(&stamp_str) {
            if let Some(blocked) = stamp_json.get("untrusted_blocked").and_then(|v| v.as_array()) {
                for comp in blocked.iter().filter_map(|v| v.as_str()) {
                    aether_web_ssr::native_views::register_native_view_untrusted_policy(comp, true);
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(&staged_views_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let comp = entry.file_name().to_string_lossy().to_string();
                let web_html = p.join("web.html");
                if web_html.is_file() {
                    if let Ok(template) = fs::read_to_string(&web_html) {
                        let style = fs::read_to_string(p.join("web.css")).ok();
                        let script = fs::read_to_string(p.join("web.js")).ok();
                        aether_web_ssr::native_views::register_native_view_template(
                            &comp,
                            &template,
                            style.as_deref(),
                            script.as_deref(),
                        );
                    }
                }
            }
        }
    }

    // `stage-web` above writes the catalog for apps with native view packages;
    // otherwise keep the compiler-generated fallback current.
    let app_root = src_dir.parent().unwrap_or(src_dir);
    if let Err(e) = aether_a2ui_compiler::refresh_native_views_catalog(app_root, dist_dir) {
        eprintln!("⚠️  [A2UI] Could not write dist/a2ui/catalog.json: {e}");
    }

    Ok(())
}

pub(super) fn print_manifest_summary(
    src: &str,
    dist: &str,
    target: &str,
    mode: &str,
    count: usize,
    ms: u128,
    items: &[ExportedItem],
) {
    println!("================================================================================");
    println!("🚀 Aether Build Complete (`src/` ➔ `dist/`)");
    println!("================================================================================");
    println!("Source Directory   : {}", src);
    println!("Distribution Target: {}", dist);
    println!("Platform Target    : {} (Mobile .pb + Web .html/.js)", target);
    println!("Execution Mode     : {} (default)", mode);
    println!(
        "SDK Runtimes       : {}/_aether/scripts/ (aether.<hash>.js, aether.latest.js, aether.css)",
        dist
    );
    println!("Production Bundle  : {}/_aether/bundles/bundle.global.latest.pb (Generated)", dist);
    println!("--------------------------------------------------------------------------------");
    println!("Compiled Artifacts ({}):", count);
    println!("--------------------------------------------------------------------------------");
    println!(
        "{:<24} {:<14} {:<14} {:<16} {:<24}",
        "ROUTE / ASSET", "MOBILE (.pb)", "WEB (.json)", "WEB (SSR .html)", "HASH KEY / STATE"
    );
    println!("--------------------------------------------------------------------------------");
    for item in items {
        let mob = if item.has_mobile_pb { "✓" } else { "N/A" };
        let w_json = if item.has_web_json { "✓" } else { "N/A" };
        let w_html = if item.has_web_html { "✓" } else { "N/A" };
        println!(
            "{:<24} {:<14} {:<14} {:<16} {:<24}",
            item.route, mob, w_json, w_html, item.hash_key
        );
    }
    println!("================================================================================");
    println!("✨ {} artifacts successfully compiled & bundled to {} in {}ms.", count, dist, ms);
    println!("================================================================================");
}

/// The shared Brotli dictionary (`protocol/dictionary/aether_v1.dict`), built
/// into the bundler so every build (Bazel, Cargo, `aether build`) can write it.
const AETHER_DICTIONARY: &[u8] = include_bytes!("../../protocol/dictionary/aether_v1.dict");

/// Writes the shared Brotli dictionary into `dist/_aether/dict/` when the app
/// config turns `server.compression_dictionary` on (pages link it only then);
/// otherwise removes one a previous build left behind.
pub(super) fn write_brotli_dictionary(
    enabled: bool,
    aether_dict_dir: &Path,
    manifest_items: &mut Vec<ExportedItem>,
) {
    const NAMES: [&str; 2] = ["aether_v1.dict", "aether.latest.dict"];
    if !enabled {
        for name in NAMES {
            let _ = fs::remove_file(aether_dict_dir.join(name));
        }
        let _ = fs::remove_dir(aether_dict_dir); // Only when empty.
        return;
    }
    let _ = fs::create_dir_all(aether_dict_dir);
    for name in NAMES {
        // `aether.latest.dict` is an on-disk convenience copy.
        let _ = fs::write(aether_dict_dir.join(name), AETHER_DICTIONARY);
    }
    manifest_items.push(ExportedItem {
        route: format!("/_aether/dict/{}", NAMES[0]),
        has_mobile_pb: true,
        has_web_json: false,
        has_web_html: true,
        hash_key: format!("{} (Shared Brotli Dictionary)", NAMES[0]),
    });
}

/// Multiplatform app icon and static asset pipeline (web, Android, iOS): generates the icon set
/// from `app_icon` / `src/icon.svg` in pure Rust, or copies the favicons and `icon.png` the app
/// ships.
pub(super) fn write_app_icons(
    src_path: &Path,
    dist_path: &Path,
    app_name: &str,
    configured_app_icon_svg: Option<&Path>,
    platforms: &[String],
    manifest_items: &mut Vec<ExportedItem>,
) {
    let default_icon_svg = src_path.join("icon.svg");
    let resolved_svg = configured_app_icon_svg
        .filter(|p| p.is_file())
        .or_else(|| default_icon_svg.is_file().then_some(default_icon_svg.as_path()));
    let src_favicon_svg = src_path.join("favicon.svg");
    let src_favicon_ico = src_path.join("favicon.ico");
    let src_icon_png = src_path.join("icon.png");

    if let Some(svg_path) = resolved_svg {
        aether_render_lib::generate_app_icon_assets(svg_path, dist_path, app_name, platforms);

        manifest_items.push(ExportedItem {
            route: "/favicon.svg".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "favicon.svg (Vector Favicon)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: "/favicon.ico".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "favicon.ico (Multi-Res ICO)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: "/apple-touch-icon.png".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "apple-touch-icon.png (iOS Web Clip)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: "/icon-192.png".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "icon-192.png (PWA Icon)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: "/icon-512.png".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "icon-512.png (PWA Splash)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: "/site.webmanifest".to_string(),
            has_mobile_pb: false,
            has_web_json: true,
            has_web_html: false,
            hash_key: "site.webmanifest (Web App Manifest)".to_string(),
        });
    } else if src_favicon_svg.exists() {
        let _ = fs::copy(&src_favicon_svg, dist_path.join("favicon.svg"));
        manifest_items.push(ExportedItem {
            route: "/favicon.svg".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "favicon.svg (App Icon)".to_string(),
        });
    }

    if src_favicon_ico.exists() && !dist_path.join("favicon.ico").exists() {
        let _ = fs::copy(&src_favicon_ico, dist_path.join("favicon.ico"));
        manifest_items.push(ExportedItem {
            route: "/favicon.ico".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "favicon.ico (Legacy Icon)".to_string(),
        });
    }

    if src_icon_png.exists() {
        let _ = fs::copy(&src_icon_png, dist_path.join("icon.png"));
        manifest_items.push(ExportedItem {
            route: "/icon.png".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "icon.png (Raster Icon)".to_string(),
        });
    }
}

/// Writes `sitemap.xml` (every web page in `manifest_items`) and `robots.txt`. `site_url`
/// defaults to the local dev server.
/// Writes `sitemap.xml`, `robots.txt` and `.nojekyll`. The sitemap lists each
/// page at the URL it is published at: under `base_path`, and as
/// `<route>.html` with the `html` `url_style` (`aether_common::route_url`).
pub(super) fn write_sitemap_and_robots(
    site_url: &str,
    base_path: &str,
    url_style: &str,
    dist_path: &Path,
    manifest_items: &mut Vec<ExportedItem>,
) {
    use aether_common::route_url::{asset_url, display_url, UrlStyle};
    let mut sitemap_entries = Vec::new();
    let now_date = "2026-08-02";
    let s_origin = if !site_url.is_empty() { site_url } else { "http://127.0.0.1:8080" };
    let s_origin = s_origin.trim_end_matches('/');
    let style = UrlStyle::parse(url_style);

    for item in manifest_items.iter() {
        if item.has_web_html
            && !item.route.starts_with("/_aether")
            && !item.route.starts_with("/styles/")
        {
            let priority = if item.route == "/index"
                || item.route == "/"
                || item.route == "/jsx/00_overview_hub"
            {
                "1.0"
            } else {
                "0.8"
            };
            sitemap_entries.push(format!(
                "  <url>\n    <loc>{}{}</loc>\n    <lastmod>{}</lastmod>\n    <changefreq>daily</changefreq>\n    <priority>{}</priority>\n  </url>",
                s_origin,
                display_url(&item.route, base_path, style),
                now_date,
                priority
            ));
        }
    }

    let sitemap_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
{}
</urlset>
"#,
        sitemap_entries.join("\n")
    );

    // Crawlers read only the host's root `robots.txt`: an app under a base
    // path names its sitemap from the host's own.
    let robots_txt = format!(
        "User-agent: *\nAllow: /\n\nSitemap: {}{}\n",
        s_origin,
        asset_url("/sitemap.xml", base_path)
    );

    let sitemap_path = dist_path.join("sitemap.xml");
    let robots_path = dist_path.join("robots.txt");
    let nojekyll_path = dist_path.join(".nojekyll");
    let _ = fs::write(&sitemap_path, sitemap_xml);
    let _ = fs::write(&robots_path, robots_txt);
    let _ = fs::write(&nojekyll_path, "");

    manifest_items.push(ExportedItem {
        route: "/sitemap.xml".to_string(),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: "sitemap.xml (SEO Engine)".to_string(),
    });

    manifest_items.push(ExportedItem {
        route: "/robots.txt".to_string(),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: "robots.txt (SEO Engine)".to_string(),
    });
}

pub(super) fn collect_static_studio_workspace_tree(
    src_root: &Path,
    current_dir: &Path,
    directories: &mut std::collections::BTreeMap<String, Vec<serde_json::Value>>,
    sources: &mut std::collections::BTreeMap<String, String>,
) {
    let Ok(entries) = fs::read_dir(current_dir) else {
        return;
    };
    let rel_dir = current_dir
        .strip_prefix(src_root)
        .ok()
        .and_then(|p| p.to_str())
        .unwrap_or("")
        .replace('\\', "/");

    let mut dir_items: Vec<(bool, String, serde_json::Value)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || name == "node_modules"
            || name == "BUILD"
            || name == "BUILD.bazel"
        {
            continue;
        }
        let rel_path = path
            .strip_prefix(src_root)
            .ok()
            .and_then(|p| p.to_str())
            .unwrap_or(name)
            .replace('\\', "/");
        if path.is_dir() {
            dir_items.push((
                true,
                name.to_string(),
                serde_json::json!({
                    "name": name,
                    "path": rel_path,
                    "is_dir": true,
                }),
            ));
            collect_static_studio_workspace_tree(src_root, &path, directories, sources);
        } else if path.is_file() {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(
                ext,
                "tsx"
                    | "jsx"
                    | "ts"
                    | "js"
                    | "kt"
                    | "kts"
                    | "swift"
                    | "dart"
                    | "md"
                    | "html"
                    | "css"
                    | "json"
                    | "jsonl"
                    | "a2ui"
                    | "svg"
            ) {
                if let Ok(content) = fs::read_to_string(&path) {
                    sources.insert(rel_path.clone(), content);
                    dir_items.push((
                        false,
                        name.to_string(),
                        serde_json::json!({
                            "name": name,
                            "path": rel_path,
                            "is_dir": false,
                        }),
                    ));
                }
            }
        }
    }
    dir_items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    directories.insert(rel_dir, dir_items.into_iter().map(|(_, _, val)| val).collect());
}

/// Emits embedded `/_aether/studio/*` assets and static read-only `/_aether/api/dev/*`
/// JSON snapshots for development builds and for production builds of apps with
/// `"studio": {"static": true}`, enabling Aether Studio to run in Read-Only Static
/// Playground Mode on static CDNs (e.g. GitHub Pages).
/// For every route page written as `<dir>/index.html` / `<dir>/index.pb`,
/// also writes `<dir>.html` / `<dir>.pb` unless a route of that name was
/// written: clients fetch a route's page as `<route>.<ext>`
/// (`aether_common::route_url`), so on a static host `/docs` must resolve
/// without a server mapping it to `docs/index.*`. Framework asset directories
/// are skipped. The aliases written are listed in [`ROUTE_ALIASES_FILE`], so
/// the next (incremental) build refreshes them rather than mistaking them for
/// route pages.
pub(super) fn write_directory_route_aliases(dist_path: &Path) {
    const SKIP_DIRS: &[&str] = &[
        "_aether/scripts",
        "_aether/styles",
        "_aether/bundles",
        "_aether/dict",
        "_aether/api",
        "_aether/assets",
        "native_views",
        "node_modules",
    ];
    fn walk(
        root: &Path,
        dir: &Path,
        previous: &std::collections::BTreeSet<String>,
        written: &mut std::collections::BTreeSet<String>,
    ) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if SKIP_DIRS.iter().any(|s| rel == *s || rel.starts_with(&format!("{s}/"))) {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            for ext in ["html", "pb"] {
                let index = path.join(format!("index.{ext}"));
                // Not `with_extension`: a directory named `v1.2` is `v1.2.html`.
                let alias = dir.join(format!("{name}.{ext}"));
                let alias_rel = format!("{rel}.{ext}");
                if index.is_file() && (!alias.exists() || previous.contains(&alias_rel)) {
                    if fs::copy(&index, &alias).is_ok() {
                        written.insert(alias_rel);
                    }
                }
            }
            walk(root, &path, previous, written);
        }
    }
    let list = dist_path.join(ROUTE_ALIASES_FILE);
    let previous: std::collections::BTreeSet<String> = fs::read_to_string(&list)
        .map(|s| s.lines().map(str::to_string).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();
    let mut written = std::collections::BTreeSet::new();
    walk(dist_path, dist_path, &previous, &mut written);
    // An alias whose directory route is gone is removed with it.
    for stale in previous.difference(&written) {
        let _ = fs::remove_file(dist_path.join(stale));
    }
    if let Some(parent) = list.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body: String = written.iter().map(|l| format!("{l}\n")).collect();
    let _ = fs::write(&list, body);
}

/// Under `dist/`: the `<dir>.html` / `<dir>.pb` aliases
/// [`write_directory_route_aliases`] wrote, one per line.
pub(super) const ROUTE_ALIASES_FILE: &str = "_aether/route_aliases.txt";

pub(super) fn write_static_studio_assets_and_snapshots(
    src_path: &Path,
    dist_path: &Path,
    app_config: &AppConfigSettings,
    production: bool,
) {
    // Development builds carry Studio for the dev server; a production build
    // only when the app ships a static, read-only Studio (`studio.static`).
    let static_studio = production;
    if static_studio && !app_config.static_studio {
        return;
    }

    let studio_dist_dir = dist_path.join("_aether/studio");
    let _ = fs::create_dir_all(&studio_dist_dir);

    const STUDIO_TEXT_ASSETS: &[&str] = &[
        "components/editor.html",
        "styles/studio.css",
        "scripts/host_bridge.js",
        "scripts/dev_pill.js",
        "styles/dev_pill.css",
        "vendor/codemirror/codemirror.js",
        "vendor/codemirror/codemirror.css",
        "vendor/codemirror/theme.css",
        "vendor/codemirror/xml.js",
        "vendor/codemirror/javascript.js",
        "vendor/codemirror/css.js",
        "vendor/codemirror/htmlmixed.js",
        "vendor/codemirror/jsx.js",
        "vendor/codemirror/clike.js",
        "vendor/codemirror/swift.js",
        "vendor/codemirror/dart.js",
        "vendor/codemirror/overlay.js",
        "vendor/codemirror/markdown.js",
        "vendor/codemirror/gfm.js",
        "images/aetherux_icon_black.svg",
        "images/aetherux_icon_white.svg",
        "images/aetherux_logo_black.svg",
        "images/aetherux_logo_white.svg",
    ];

    for &rel in STUDIO_TEXT_ASSETS {
        #[cfg(feature = "bazel")]
        let content_opt: Option<String> =
            aether_studio_assets::get_embedded_studio_asset(rel).map(|(s, _)| s.to_string());
        #[cfg(not(feature = "bazel"))]
        let content_opt: Option<String> = {
            let project_root = src_path
                .ancestors()
                .find(|p| p.join("server/studio").exists())
                .map(|p| p.to_path_buf());
            project_root.and_then(|root| {
                fs::read_to_string(root.join("server/studio/dist").join(rel))
                    .or_else(|_| fs::read_to_string(root.join("server/studio/src").join(rel)))
                    .ok()
            })
        };

        if let Some(content) = content_opt {
            let out_file = studio_dist_dir.join(rel);
            if let Some(parent) = out_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&out_file, content);
        }
    }

    #[cfg(feature = "bazel")]
    if let Some((fav_bytes, _)) =
        aether_studio_assets::get_embedded_studio_asset_bytes("images/favicon.ico")
    {
        let fav_out = studio_dist_dir.join("images/favicon.ico");
        if let Some(parent) = fav_out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&fav_out, fav_bytes);
    }

    // A static Studio (a production build served by a plain host) runs read-only against the
    // snapshots below: stamp `data-ae-static-studio="true"` and point the simulator at the
    // app's static entry page.
    let studio_index_path = studio_dist_dir.join("index.html");
    if static_studio {
        if let Ok(raw_studio_html) = fs::read_to_string(&studio_index_path) {
            let patched_studio_html = raw_studio_html
                .replacen("<html ", "<html data-ae-static-studio=\"true\" ", 1)
                .replace(r#"src="/_aether/index.tsx""#, r#"src="/index.html""#)
                .replace(r#"src="/_aether/index""#, r#"src="/index.html""#);
            let _ = fs::write(&studio_index_path, &patched_studio_html);
        }
    }

    // Mirror the docs entrypoint under `dist/_aether/` so `/_aether/docs` links resolve on
    // static hosts.
    let from = dist_path.join("docs/index.html");
    if from.is_file() {
        let to = dist_path.join("_aether/docs/index.html");
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::copy(&from, &to);
    }

    // Emit static read-only dev API snapshots under `dist/_aether/api/dev/`.
    let dev_api_dir = dist_path.join("_aether/api/dev");
    let workspace_api_dir = dev_api_dir.join("workspace");
    let _ = fs::create_dir_all(&workspace_api_dir);

    let default_path = if src_path.join("index.tsx").is_file() {
        "/index.tsx"
    } else if src_path.join("jsx/00_overview_hub.tsx").is_file() {
        "/jsx/00_overview_hub.tsx"
    } else {
        "/index"
    };
    let metadata_json = serde_json::json!({
        "default_path": default_path,
        "base_path": app_config.base_path.as_str(),
        "workspace_root": "",
        "source_root": "src",
        "project_root": "",
        "workspace_type": "static",
        "supported_extensions": [".tsx", ".kt", ".kts", ".swift", ".dart", ".md", ".html", ".json", ".a2ui", ".a2ui.json", ".a2ui.jsonl"],
        "compiler": {
            "profile": app_config.compiler_profile.as_str(),
            "log_level": app_config.log_level.as_str(),
        },
        "scripting": "enabled",
    });
    let _ = fs::write(
        workspace_api_dir.join("metadata"),
        serde_json::to_string(&metadata_json).unwrap_or_default(),
    );

    let changes_json = serde_json::json!({
        "has_changes": false,
        "version": 1,
        "changes": [],
    });
    let _ = fs::write(
        workspace_api_dir.join("changes"),
        serde_json::to_string(&changes_json).unwrap_or_default(),
    );

    let diagnostics_json = serde_json::json!({
        "diagnostics": [],
        "has_error": false,
    });
    let _ = fs::write(
        workspace_api_dir.join("diagnostics"),
        serde_json::to_string(&diagnostics_json).unwrap_or_default(),
    );

    let logs_json = serde_json::json!({
        "logs": [],
    });
    let _ =
        fs::write(dev_api_dir.join("logs"), serde_json::to_string(&logs_json).unwrap_or_default());

    let mut directories = std::collections::BTreeMap::new();
    let mut sources = std::collections::BTreeMap::new();
    collect_static_studio_workspace_tree(src_path, src_path, &mut directories, &mut sources);
    let files_snapshot = serde_json::json!({
        "static_snapshot": true,
        "directories": directories,
        "sources": sources,
    });
    let _ = fs::write(
        workspace_api_dir.join("files"),
        serde_json::to_string(&files_snapshot).unwrap_or_default(),
    );
}
