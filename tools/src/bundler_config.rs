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

//! The app config (`aether_app_config.json`), app policy, route trust and web plugin checks.

use super::*;

#[derive(Debug, Clone)]
pub(super) struct ExportedItem {
    pub(super) route: String,
    pub(super) has_mobile_pb: bool,
    pub(super) has_web_json: bool,
    pub(super) has_web_html: bool,
    pub(super) hash_key: String,
}

pub(super) struct AppConfigSettings {
    pub(super) app_name: String,
    app_version: String,
    pub(super) site_url: String,
    pub(super) tokens_config: Option<PathBuf>,
    pub(super) web_sdk_dir: String,
    pub(super) styles_dir: String,
    pub(super) bundles_dir: String,
    bundle_filename_pattern: String,
    bundle_version_strategy: String,
    pub(super) manifests_dir: String,
    manifest_filename_pattern: String,
    manifest_version_strategy: String,
    pub(super) offline_mode: String,
    /// The web offline options (`offline` / `web.offline` object).
    pub(super) offline_web: aether_common::offline::OfflineWebConfig,
    pub(super) web_global_styles: Vec<PathBuf>,
    pub(super) markdown_mounts: Vec<serde_json::Value>,
    pub(super) compiler_profile: String,
    /// `compiler.component_libraries`: modules whose components every route
    /// may use without importing them (`CompileOptions::component_libraries`).
    pub(super) component_libraries: Vec<String>,
    pub(super) scripting_enabled: bool,
    pub(super) audit_enabled: bool,
    pub(super) audit_viewports: Option<String>,
    pub(super) log_level: String,
    pub(super) trusted_routes: Vec<String>,
    pub(super) allowed_rpcs: Vec<String>,
    pub(super) endpoints: aether_common::endpoints::EndpointsConfig,
    pub(super) prefetch: String,
    pub(super) raw_config_content: String,
    pub(super) framework_styles: aether_web_ssr::css::FrameworkStylesConfig,
    pub(super) framework_scripts: aether_web_ssr::css::FrameworkScriptsConfig,
    app_styles: aether_web_ssr::css::AppStylesConfig,
    pub(super) web_head: aether_web_ssr::web::WebHeadConfig,
    pub(super) compression_dictionary: bool,
    /// The app's web runtime plan (`aether_runtime_plan::resolve`, for this
    /// build's mode), or every problem with its `web.plugins`. The build fails
    /// on an error ([`AppConfigSettings::plan`]).
    pub(super) runtime_plan: Result<aether_runtime_plan::Plan, aether_runtime_plan::PlanError>,
    /// The app config the plan is resolved from, and its name for messages.
    pub(super) runtime_plan_config: (serde_json::Value, String),
    /// Every plugin the app's pages can use: the plan's, plus the app's own
    /// compiled plugins (`web.custom_plugins`).
    pub(super) enabled_web_plugins: std::collections::HashSet<String>,
    pub(super) custom_plugins: Vec<String>,
    /// The app's web runtime (`(code, hash)`), once built: what every page
    /// renders with.
    pub(super) app_runtime: Option<(String, String)>,
    /// `studio.static`: a production build also ships a read-only Aether
    /// Studio at `/_aether/studio` for static hosts.
    pub(super) static_studio: bool,
    /// `base_path`, normalized (`aether_common::route::normalize_base_path`).
    pub(super) base_path: String,
    /// `url_style` (`"clean"` or `"html"`): how a static build's pages link
    /// their routes and show them in the address bar (`sys.url_style`).
    /// `"html"` for a plain static host that only serves `<route>.html`.
    pub(super) url_style: String,
    pub(super) default_locale: String,
    pub(super) supported_locales: Vec<String>,
    pub(super) locales_dir: String,
    pub(super) platforms: Vec<String>,
    pub(super) app_kind: String,
    pub(super) app_icon_svg: Option<PathBuf>,
    pub(super) bundle_mock_data: Option<bool>,
    pub(super) icons_config: Result<aether_common::icons_config::IconsConfig, String>,
    pub(super) config_warnings: Vec<String>,
}

/// Returns `true` when the bundler is executing a production/release build
/// (`AETHER_PROD=1`, `AETHER_RELEASE=1`, or `AETHER_MODE=production|prod|release`).
pub(super) fn is_production_build() -> bool {
    if std::env::var("AETHER_PROD").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return true;
    }
    if std::env::var("AETHER_RELEASE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return true;
    }
    if let Ok(mode) = std::env::var("AETHER_MODE") {
        let m = mode.trim().to_ascii_lowercase();
        if matches!(m.as_str(), "production" | "prod" | "release") {
            return true;
        }
        if matches!(m.as_str(), "dev" | "development") {
            return false;
        }
    }
    false
}

/// Resolves the companion `<route>.mock.json` sidecar file path for a layout source file.
pub(super) fn mock_json_path_for_source(file_path: &Path) -> PathBuf {
    let s = file_path.to_string_lossy();
    for ext in [".a2ui.jsonl", ".a2ui.json"] {
        if let Some(stem) = s.strip_suffix(ext) {
            return PathBuf::from(format!("{stem}.mock.json"));
        }
    }
    file_path.with_extension("mock.json")
}

/// Reads and validates a route's `<route>.mock.json` sidecar if present and non-empty.
pub(super) fn load_route_mock_json(file_path: &Path) -> Option<String> {
    let mock_path = mock_json_path_for_source(file_path);
    if !mock_path.is_file() {
        return None;
    }
    let content = fs::read_to_string(&mock_path).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&content).ok()?;
    if val.as_object().is_none_or(|m| m.is_empty()) {
        return None;
    }
    serde_json::to_string(&val).ok().or(Some(content))
}

/// Overlays `<route>.mock.json` onto a route's initial state for static
/// `url_style = "html"` pages (where no Aether server merges mocks per request).
/// A top-level `"sys"` object is merged key-by-key so mocks like `index.mock.json`
/// (`{"sys": {"theme": "light"}}`) preserve `platform`, `scale`, `locale`, and `dir`.
pub(super) fn merge_mock_state_into(
    base: &serde_json::Value,
    mock_json: &str,
) -> Option<serde_json::Value> {
    let serde_json::Value::Object(mock_obj) =
        serde_json::from_str::<serde_json::Value>(mock_json).ok()?
    else {
        return None;
    };
    if mock_obj.is_empty() {
        return None;
    }
    let mut merged = base.clone();
    let obj = merged.as_object_mut()?;
    for (k, v) in mock_obj {
        if k == "sys" {
            if let serde_json::Value::Object(mock_sys) = v {
                match obj.get_mut("sys").and_then(|s| s.as_object_mut()) {
                    Some(base_sys) => {
                        for (sk, sv) in mock_sys {
                            base_sys.insert(sk, sv);
                        }
                    }
                    None => {
                        obj.insert(k, serde_json::Value::Object(mock_sys));
                    }
                }
            }
            continue;
        }
        obj.insert(k, v);
    }
    Some(merged)
}

impl AppConfigSettings {
    /// Whether this build should attach `<route>.mock.json` sidecar files as
    /// `StateDelta` (`state_delta`) on bundled `ProtoLayoutTemplate` and static
    /// `<route>.pb` `LayoutResponse` envelopes.
    ///
    /// Enabled in development mode (`!is_production_build()`), for standalone
    /// showcase/developer-host apps (`app_kind == "dev_host"`), or when
    /// `AETHER_BUNDLE_MOCKS=1` is set.
    pub(super) fn should_bundle_mock_state(&self) -> bool {
        if let Ok(val) = std::env::var("AETHER_BUNDLE_MOCKS") {
            let trimmed = val.trim().to_ascii_lowercase();
            if matches!(trimmed.as_str(), "1" | "true" | "yes") {
                return true;
            }
            if matches!(trimmed.as_str(), "0" | "false" | "no") {
                return false;
            }
        }
        if let Some(explicit) = self.bundle_mock_data {
            return explicit;
        }
        if self.app_kind.eq_ignore_ascii_case("dev_host") {
            return true;
        }
        !is_production_build()
    }

    /// Whether this build should emit `.windows.` design-token, seed, and bundle
    /// artifacts in `dist/`. True only when `--target windows` is passed or the app's
    /// `aether_app_config.json` includes `"windows"` in `"platforms"`.
    pub(super) fn has_windows_target(&self, cli_target: &str) -> bool {
        cli_target.eq_ignore_ascii_case("windows")
            || self.platforms.iter().any(|p| p.eq_ignore_ascii_case("windows"))
    }
}

/// Whether a `scripting` string (the app config value or `--scripting`) enables scripting:
/// "disabled", "false", "off" and "no" (any case) disable it, as the server's
/// `ScriptingSetting::is_enabled` reads them.
pub(super) fn scripting_value_enabled(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "disabled" | "false" | "off" | "no")
}

pub(super) fn load_app_config(src_path: &Path) -> AppConfigSettings {
    let mut settings = AppConfigSettings {
        app_name: "tutorial".to_string(),
        app_version: "1.2.0".to_string(),
        site_url: String::new(),
        tokens_config: None,
        web_sdk_dir: "_aether/scripts".to_string(),
        styles_dir: "_aether/styles".to_string(),
        bundles_dir: "_aether/bundles".to_string(),
        bundle_filename_pattern: "{name}_{version}.pb".to_string(),
        bundle_version_strategy: "timestamp".to_string(),
        manifests_dir: "_aether/manifests".to_string(),
        manifest_filename_pattern: "layout_manifest".to_string(),
        manifest_version_strategy: "static".to_string(),
        offline_mode: "lazy".to_string(),
        offline_web: aether_common::offline::OfflineWebConfig::default(),
        web_global_styles: Vec::new(),
        markdown_mounts: Vec::new(),
        compiler_profile: "parity".to_string(),
        component_libraries: Vec::new(),
        scripting_enabled: true,
        audit_enabled: !std::env::var("AETHER_NO_AUDIT")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
        audit_viewports: None,
        log_level: "warn".to_string(),
        trusted_routes: Vec::new(),
        allowed_rpcs: Vec::new(),
        endpoints: aether_common::endpoints::EndpointsConfig::default(),
        prefetch: "hover".to_string(),
        raw_config_content: String::new(),
        framework_styles: aether_web_ssr::css::FrameworkStylesConfig::default(),
        framework_scripts: aether_web_ssr::css::FrameworkScriptsConfig::default(),
        app_styles: aether_web_ssr::css::AppStylesConfig::default(),
        web_head: aether_web_ssr::web::WebHeadConfig::default(),
        compression_dictionary: false,
        runtime_plan: runtime_plan_for(
            &serde_json::json!({}),
            "aether_app_config.json",
            &Default::default(),
        ),
        runtime_plan_config: (serde_json::json!({}), "aether_app_config.json".to_string()),
        enabled_web_plugins: std::collections::HashSet::new(),
        custom_plugins: Vec::new(),
        static_studio: false,
        app_runtime: None,
        base_path: String::new(),
        url_style: String::new(),
        default_locale: "en".to_string(),
        supported_locales: vec!["en".to_string()],
        locales_dir: "locales".to_string(),
        platforms: Vec::new(),
        app_kind: String::new(),
        app_icon_svg: None,
        bundle_mock_data: None,
        icons_config: Ok(aether_common::icons_config::IconsConfig::default()),
        config_warnings: Vec::new(),
    };

    let mut cand_list = Vec::new();
    if let Some(p) = src_path.parent() {
        cand_list.push(p.join("aether_app_config.json"));
    }
    cand_list.push(src_path.join("aether_app_config.json"));
    cand_list.push(PathBuf::from("apps/aetherux/aether_app_config.json"));
    cand_list.push(PathBuf::from("aether_app_config.json"));

    let mut explicit_tokens = false;
    let mut explicit_global_styles = false;
    for cand in &cand_list {
        if cand.exists() {
            if let Ok(content) = fs::read_to_string(cand) {
                settings.raw_config_content = content.clone();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                        settings.app_name = n.to_string();
                    }
                    if let Some(ver) = v.get("version").and_then(|s| s.as_str()) {
                        settings.app_version = ver.to_string();
                    }
                    if let Some(ak) = v.get("app_kind").and_then(|s| s.as_str()) {
                        settings.app_kind = ak.trim().to_string();
                    }
                    if let Some(bm) = v
                        .get("bundle_mock_data")
                        .or_else(|| v.pointer("/offline/bundle_mock_data"))
                        .and_then(|b| b.as_bool())
                    {
                        settings.bundle_mock_data = Some(bm);
                    }
                    if let Some(su) =
                        v.get("site_url").or_else(|| v.get("site")).and_then(|s| s.as_str())
                    {
                        settings.site_url = su.trim().trim_end_matches('/').to_string();
                    }
                    if let Some(tc_val) = v
                        .pointer("/app_styles/tokens")
                        .or_else(|| v.pointer("/styles/tokens_config"))
                    {
                        explicit_tokens = true;
                        if let Some(tc) = tc_val.as_str() {
                            if !tc.trim().is_empty() {
                                settings.tokens_config = Some(PathBuf::from(tc));
                            }
                        }
                    }
                    if let Some(sdk) = v.pointer("/web/sdk_dir").and_then(|s| s.as_str()) {
                        settings.web_sdk_dir = sdk.to_string();
                    }
                    if let Some(gs_val) = v
                        .pointer("/app_styles/global_styles")
                        .or_else(|| v.pointer("/styles/global_styles"))
                        .or_else(|| v.pointer("/web/global_styles"))
                    {
                        explicit_global_styles = true;
                        if let Some(arr) = gs_val.as_array() {
                            for item in arr {
                                if let Some(rel) = item.as_str() {
                                    settings.web_global_styles.push(PathBuf::from(rel));
                                }
                            }
                        }
                    }
                    let (default_app_logo, app_icon_warning) =
                        aether_common::icons_config::resolve_app_icon_value(&v);
                    if let Some(warn) = app_icon_warning {
                        let msg = format!("{}: {warn}", cand.display());
                        eprintln!("⚠️  [Bundler Config Warning] {msg}");
                        settings.config_warnings.push(msg);
                    }
                    let is_app_local_cfg = src_path
                        .parent()
                        .is_some_and(|p| cand == &p.join("aether_app_config.json"))
                        || cand == &src_path.join("aether_app_config.json");
                    if is_app_local_cfg {
                        if let Some(logo_val) = default_app_logo {
                            let rel_opt = logo_val.as_str().or_else(|| {
                                logo_val
                                    .get("light")
                                    .or_else(|| logo_val.get("src"))
                                    .and_then(|s| s.as_str())
                            });
                            if let Some(rel) = rel_opt {
                                let cleaned = rel.trim().trim_start_matches('/');
                                if cleaned.to_ascii_lowercase().ends_with(".svg") {
                                    let cand_in_src = src_path.join(cleaned);
                                    let cand_in_app = src_path.parent().map(|p| p.join(cleaned));
                                    if cand_in_src.is_file() {
                                        settings.app_icon_svg = Some(cand_in_src);
                                    } else if let Some(p) = cand_in_app.filter(|p| p.is_file()) {
                                        settings.app_icon_svg = Some(p);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(mm) = v.get("markdown_mounts").and_then(|m| m.as_array()) {
                        settings.markdown_mounts = mm.clone();
                        aether_md_compiler::apply_default_logo_to_mounts(
                            &mut settings.markdown_mounts,
                            default_app_logo,
                        );
                    }
                    let app_dir = cand.parent().unwrap_or(src_path);
                    settings.icons_config =
                        aether_common::icons_config::IconsConfig::from_app_config(&v)
                            .and_then(|mut ic| {
                                ic.discover_dir_entries(app_dir)?;
                                Ok(ic)
                            })
                            .map_err(|e| format!("{}: {e}", cand.display()));
                    if let Some(sd) = v
                        .pointer("/styles/dir")
                        .or_else(|| v.get("styles_dir"))
                        .or_else(|| v.pointer("/web/styles_dir"))
                        .and_then(|s| s.as_str())
                    {
                        settings.styles_dir = sd.to_string();
                    }
                    if let Some(bd) = v
                        .pointer("/bundles/dir")
                        .or_else(|| v.get("bundles_dir"))
                        .and_then(|s| s.as_str())
                    {
                        settings.bundles_dir = bd.to_string();
                    }
                    if let Some(bp) = v
                        .pointer("/bundles/filename_pattern")
                        .or_else(|| v.get("bundle_filename_pattern"))
                        .and_then(|s| s.as_str())
                    {
                        settings.bundle_filename_pattern = bp.to_string();
                    }
                    if let Some(bvs) =
                        v.pointer("/bundles/version_strategy").and_then(|s| s.as_str())
                    {
                        settings.bundle_version_strategy = bvs.to_string();
                    }
                    if let Some(md) = v
                        .pointer("/manifests/dir")
                        .or_else(|| v.get("manifests_dir"))
                        .and_then(|s| s.as_str())
                    {
                        settings.manifests_dir = md.to_string();
                    }
                    if let Some(mp) = v
                        .pointer("/manifests/filename_pattern")
                        .or_else(|| v.get("manifest_filename_pattern"))
                        .and_then(|s| s.as_str())
                    {
                        settings.manifest_filename_pattern = mp.to_string();
                    }
                    if let Some(mvs) =
                        v.pointer("/manifests/version_strategy").and_then(|s| s.as_str())
                    {
                        settings.manifest_version_strategy = mvs.to_string();
                    }
                    if let Some(off_str) = v.get("offline").and_then(|s| s.as_str()) {
                        settings.offline_mode = off_str.to_string();
                    } else if let Some(off_web) = v.pointer("/offline/web").and_then(|s| s.as_str())
                    {
                        settings.offline_mode = off_web.to_string();
                    } else if let Some(off_web2) =
                        v.pointer("/web/offline").and_then(|s| s.as_str())
                    {
                        settings.offline_mode = off_web2.to_string();
                    } else if let Some(mode) =
                        aether_common::offline::OfflineWebConfig::mode_from_app_config(&v)
                    {
                        settings.offline_mode = mode;
                    }
                    settings.offline_web =
                        aether_common::offline::OfflineWebConfig::from_app_config(&v);
                    if let Some(pf) = v.get("prefetch").and_then(|s| s.as_str()) {
                        settings.prefetch = pf.to_string();
                    }
                    if let Some(s_val) = v.get("scripting") {
                        if let Some(b) = s_val.as_bool() {
                            settings.scripting_enabled = b;
                        } else if let Some(s) = s_val.as_str() {
                            settings.scripting_enabled = scripting_value_enabled(s);
                        }
                    }
                    if let Some(prof) = v
                        .pointer("/compiler/profile")
                        .or_else(|| v.get("profile"))
                        .and_then(|s| s.as_str())
                    {
                        settings.compiler_profile = prof.to_string();
                    }
                    if let Some(libs) = v
                        .pointer("/compiler/component_libraries")
                        .or_else(|| v.pointer("/compiler/componentLibraries"))
                        .and_then(|l| l.as_array())
                    {
                        settings.component_libraries = libs
                            .iter()
                            .filter_map(|l| l.as_str())
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(str::to_owned)
                            .collect();
                    }
                    if let Some(lvl) = v
                        .pointer("/compiler/log_level")
                        .or_else(|| v.get("log_level"))
                        .and_then(|s| s.as_str())
                    {
                        settings.log_level = lvl.to_string();
                    }
                    if let Some(aud) = v.pointer("/compiler/audit").and_then(|b| b.as_bool()) {
                        settings.audit_enabled = aud;
                    }
                    if let Some(avp) = v
                        .pointer("/compiler/audit_viewports")
                        .or_else(|| v.get("audit_viewports"))
                        .and_then(|s| s.as_str())
                    {
                        settings.audit_viewports = Some(avp.to_string());
                    }
                    if let Some(arr) = v
                        .pointer("/sandbox/trusted_routes")
                        .or_else(|| v.get("trusted_routes"))
                        .and_then(|v| v.as_array())
                    {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                settings.trusted_routes.push(s.to_string());
                            }
                        }
                    }
                    let allowed_rpc_arr = v
                        .pointer("/sandbox/allowed_rpc")
                        .or_else(|| v.pointer("/sandbox/allowed_rpcs"))
                        .or_else(|| v.get("allowed_rpc"))
                        .or_else(|| v.get("allowed_rpcs"))
                        .and_then(|v| v.as_array());
                    if let Some(arr) = allowed_rpc_arr {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                settings.allowed_rpcs.push(s.to_string());
                            }
                        }
                    }
                    if let Ok(ep_cfg) =
                        aether_common::endpoints::EndpointsConfig::from_app_config(&v)
                    {
                        settings.endpoints = ep_cfg;
                    }
                    if let Some(fs_val) = v.get("framework_styles") {
                        if let Ok(fs_cfg) = serde_json::from_value::<
                            aether_web_ssr::css::FrameworkStylesConfig,
                        >(fs_val.clone())
                        {
                            settings.framework_styles = fs_cfg;
                        }
                    }
                    if let Some(fs_val) = v.get("framework_scripts") {
                        if let Ok(fs_cfg) = serde_json::from_value::<
                            aether_web_ssr::css::FrameworkScriptsConfig,
                        >(fs_val.clone())
                        {
                            settings.framework_scripts = fs_cfg;
                        }
                    }
                    if let Some(as_val) = v.get("app_styles") {
                        if let Ok(as_cfg) = serde_json::from_value::<
                            aether_web_ssr::css::AppStylesConfig,
                        >(as_val.clone())
                        {
                            settings.app_styles = as_cfg;
                        }
                    }
                    if let Some(wh_val) = v.pointer("/web/head") {
                        if let Ok(wh_cfg) = serde_json::from_value::<
                            aether_web_ssr::web::WebHeadConfig,
                        >(wh_val.clone())
                        {
                            settings.web_head = wh_cfg;
                        }
                    }
                    // The plugins pages load, and how: the same plan the runtime builder
                    // and the server resolve, so pages and the bundle agree.
                    settings.runtime_plan_config = (v.clone(), cand.display().to_string());
                    settings.static_studio =
                        v.pointer("/studio/static").and_then(|b| b.as_bool()).unwrap_or(false);
                    if let Some(cd) = compression_dictionary_setting(&v) {
                        settings.compression_dictionary = cd;
                    }
                    if let Some(arr) = v
                        .pointer("/web/custom_plugins")
                        .or_else(|| v.get("custom_plugins"))
                        .and_then(|v| v.as_array())
                    {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                let trimmed = s.trim();
                                if !trimmed.is_empty() {
                                    settings.custom_plugins.push(trimmed.to_string());
                                }
                            }
                        }
                    }
                    if let Some(dl) = v.pointer("/i18n/default_locale").and_then(|s| s.as_str()) {
                        let trimmed = dl.trim();
                        if !trimmed.is_empty() {
                            settings.default_locale = trimmed.to_string();
                        }
                    }
                    if let Some(arr) =
                        v.pointer("/i18n/supported_locales").and_then(|s| s.as_array())
                    {
                        let locales: Vec<String> = arr
                            .iter()
                            .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect();
                        if !locales.is_empty() {
                            settings.supported_locales = locales;
                        }
                    }
                    if let Some(ld) = v.pointer("/i18n/locales_dir").and_then(|s| s.as_str()) {
                        let trimmed = ld.trim();
                        if !trimmed.is_empty() {
                            settings.locales_dir = trimmed.to_string();
                        }
                    }
                    settings.web_head.default_locale = settings.default_locale.clone();
                    settings.web_head.supported_locales = settings.supported_locales.clone();
                    if let Some(strat) = v.pointer("/i18n/url_strategy").and_then(|s| s.as_str()) {
                        settings.web_head.locale_url_prefix =
                            strat.trim().eq_ignore_ascii_case("prefix");
                    }
                    if let Some(pdl) =
                        v.pointer("/i18n/prefix_default_locale").and_then(|b| b.as_bool())
                    {
                        settings.web_head.prefix_default_locale = pdl;
                    }
                    if let Some(arr) = v.get("platforms").and_then(|p| p.as_array()) {
                        settings.platforms = arr
                            .iter()
                            .filter_map(|x| x.as_str().map(|s| s.trim().to_ascii_lowercase()))
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    let bp = v
                        .get("base_path")
                        .and_then(|b| b.as_str())
                        .map(aether_common::route::normalize_base_path)
                        .unwrap_or_default();
                    settings.base_path = bp.clone();
                    if let Some(us) = v.get("url_style").and_then(|u| u.as_str()) {
                        settings.url_style =
                            aether_common::route_url::UrlStyle::parse(us).as_str().to_string();
                    }
                    if !bp.is_empty() {
                        let bp_no_slash = bp.trim_start_matches('/');
                        let mut extra_trusted = Vec::new();
                        for tr in &settings.trusted_routes {
                            let trimmed = tr.trim_start_matches('/');
                            if !trimmed.starts_with(bp_no_slash) {
                                extra_trusted.push(format!("{}/{}", bp_no_slash, trimmed));
                            }
                        }
                        settings.trusted_routes.extend(extra_trusted);
                    }
                    aether_common::route::extend_trusted_routes_with_markdown_mounts(
                        &mut settings.trusted_routes,
                        &settings.markdown_mounts,
                        &bp,
                    );
                }
            }
            break;
        }
    }

    // Convention-over-configuration: default to `styles/tokens.json` and
    // `styles/global.css` when `app_styles` omits them and those files exist
    // under `src/`.
    if !explicit_tokens
        && settings.tokens_config.is_none()
        && src_path.join("styles/tokens.json").exists()
    {
        settings.tokens_config = Some(PathBuf::from("styles/tokens.json"));
        settings.app_styles.tokens = Some("styles/tokens.json".to_string());
    }
    if !explicit_global_styles
        && settings.web_global_styles.is_empty()
        && src_path.join("styles/global.css").exists()
    {
        settings.web_global_styles.push(PathBuf::from("styles/global.css"));
        settings.app_styles.global_styles.push("styles/global.css".to_string());
    }

    // The documentation shell's styles ship with an app that mounts markdown,
    // unless its `framework_styles.docs` says otherwise.
    if settings.framework_styles.docs.is_none() {
        settings.framework_styles.docs = Some(!settings.markdown_mounts.is_empty());
    }
    // Pages link only the icons the icon pipeline below will serve.
    settings.web_head.icon_assets = Some(aether_web_ssr::web::IconAssets::detect(src_path));
    settings.sync_url_base();
    settings.resolve_runtime_plan(&Default::default());

    settings
}

impl AppConfigSettings {
    /// Overrides `base_path` / `url_style` (`--base-path` / `--url-style`),
    /// keeping the page head and the trusted markdown mounts in step.
    pub(super) fn override_url_base(&mut self, base_path: Option<&str>, url_style: Option<&str>) {
        if let Some(bp) = base_path {
            self.base_path = aether_common::route::normalize_base_path(bp);
            aether_common::route::extend_trusted_routes_with_markdown_mounts(
                &mut self.trusted_routes,
                &self.markdown_mounts,
                &self.base_path,
            );
        }
        if let Some(us) = url_style {
            self.url_style = aether_common::route_url::UrlStyle::parse(us).as_str().to_string();
        }
        self.sync_url_base();
    }

    /// Copies `base_path` / `url_style` into the page head (`sys.base_path` /
    /// `sys.url_style` in `__AE_SYSTEM__`).
    fn sync_url_base(&mut self) {
        self.web_head.base_path = self.base_path.clone();
        self.web_head.url_style = self.url_style.clone();
    }

    /// Runs `f` inside `aether_web_ssr::url_base::with_url_base` for this
    /// app, so the page it renders links routes and loads assets under
    /// `base_path`.
    pub(super) fn with_url_base<R>(&self, f: impl FnOnce() -> R) -> R {
        aether_web_ssr::url_base::with_url_base(&self.base_path, &self.url_style, f)
    }

    /// Stamps `sys.base_path` / `sys.url_style` into a static
    /// `LayoutResponse` (`<route>.pb`) for native clients.
    pub(super) fn stamp_url_base(&self, resp: &mut layout_rust_proto::LayoutResponse) {
        resp.set_base_path(self.base_path.clone());
        if aether_common::route_url::UrlStyle::parse(&self.url_style)
            != aether_common::route_url::UrlStyle::Clean
        {
            resp.set_url_style(self.url_style.clone());
        }
    }
}

/// The app's web runtime plan for this build's mode (`is_production_build`).
pub(super) fn runtime_plan_for(
    v: &serde_json::Value,
    config_name: &str,
    packages: &aether_runtime_plan::PackagePlugins,
) -> Result<aether_runtime_plan::Plan, aether_runtime_plan::PlanError> {
    let mode = if is_production_build() {
        aether_runtime_plan::Mode::Production
    } else {
        aether_runtime_plan::Mode::Development
    };
    aether_runtime_plan::resolve_with_packages(v, mode, config_name, packages)
}

impl AppConfigSettings {
    /// The runtime pages render with: the app's, once the build has it.
    pub(super) fn runtime_for_pages(&self) -> Option<(&str, &str)> {
        self.app_runtime.as_ref().map(|(js, hash)| (js.as_str(), hash.as_str()))
    }

    /// Resolves the app's runtime plan, with the plugins that its native view
    /// packages need.
    pub(super) fn resolve_runtime_plan(&mut self, packages: &aether_runtime_plan::PackagePlugins) {
        let (config, name) = &self.runtime_plan_config;
        self.runtime_plan = runtime_plan_for(config, name, packages);
        if let Ok(plan) = &self.runtime_plan {
            self.web_head.plugins = plan.head.clone();
            self.enabled_web_plugins = plan.enabled().into_iter().collect();
        }
    }

    /// The app's runtime plan, or the build's error listing every problem
    /// with `web.plugins`.
    pub(super) fn plan(&self) -> Result<&aether_runtime_plan::Plan, String> {
        self.runtime_plan.as_ref().map_err(|e| e.to_string())
    }
}

fn html_has_form_bind(html: &str) -> bool {
    let mut rest = html;
    while let Some(pos) = rest.find("ae-bind=") {
        let prefix = &rest[..pos];
        let is_img_tag = prefix.rfind('<').is_some_and(|lt| prefix[lt..].starts_with("<img "));
        if !is_img_tag {
            return true;
        }
        rest = &rest[pos + "ae-bind=".len()..];
    }
    false
}

const JSON_ACTION_ATTRS: &[&str] =
    &["ae-click=\"", "ae-change=\"", "ae-submit=\"", "ae-input=\"", "ae-appear=\"", "ae-action=\""];

/// Whether a JSON/object action command (an `ae-click`, ... attribute whose
/// value is a JSON object or list) contains any of `needles`. Only the
/// attribute values are searched, never the page's text.
fn json_action_commands_mention(html: &str, needles: &[&str]) -> bool {
    for attr in JSON_ACTION_ATTRS {
        let mut rest = html;
        while let Some(pos) = rest.find(attr) {
            let after = &rest[pos + attr.len()..];
            let value = &after[..after.find('"').unwrap_or(after.len())];
            let trimmed = value.trim_start();
            let is_json =
                ["{", "[", "&#123;", "&quot;{", "&quot;["].iter().any(|p| trimmed.starts_with(p));
            if is_json && needles.iter().any(|n| value.contains(n)) {
                return true;
            }
            rest = after;
        }
    }
    false
}

fn html_has_json_action_command(html: &str) -> bool {
    for attr in JSON_ACTION_ATTRS {
        let mut rest = html;
        while let Some(pos) = rest.find(attr) {
            let after = &rest[pos + attr.len()..];
            let trimmed = after.trim_start();
            if trimmed.starts_with('{')
                || trimmed.starts_with('[')
                || trimmed.starts_with("&#123;")
                || trimmed.starts_with("&quot;{")
                || trimmed.starts_with("&quot;[")
            {
                return true;
            }
            rest = after;
        }
    }
    false
}

/// Validates that every feature used by a compiled route has its owning web
/// runtime plugin enabled in `aether_app_config.json` (`web.plugins`).
pub fn validate_route_web_plugins(
    route: &str,
    html: &str,
    route_script_js: &str,
    required_plugins: &std::collections::HashSet<String>,
    is_trusted: bool,
    enabled_plugins: &std::collections::HashSet<String>,
) -> Result<(), String> {
    let mut errors = Vec::new();
    let mut check = |used: bool, feature: &str, plugins: &[&str]| {
        if !used {
            return;
        }
        for p in plugins {
            if !enabled_plugins.contains(*p) {
                errors.push(format!(
                    "route '{route}' uses {feature}, which requires plugin '{p}' (enable `web.plugins.{p}` in aether_app_config.json)"
                ));
            }
        }
    };

    check(
        html.contains("<!--ae-r:") || html.contains("<!--ae-rs:"),
        "`ae-r` / `ae-rs` repeaters",
        &["range_patching"],
    );
    check(html_has_form_bind(html), "`ae-bind` form binding", &["forms", "state"]);
    // The kernel keeps single-key slots current on its own; text whose
    // expression reads several keys re-renders on the others only through
    // the state plugin (`<!--ae-td:...-->`), and list mutations are applied
    // as `StateDelta` operations, which only the state plugin understands.
    check(
        html.contains("<!--ae-td:"),
        "text bound to an expression over several state keys",
        &["state"],
    );
    check(
        json_action_commands_mention(html, &["stateDelta", "mutateResource"]),
        "`stateDelta` / `mutateResource` list mutations",
        &["actions", "state"],
    );
    check(
        html.contains(":entities.")
            || html.contains("<!--ae-e:")
            || html.contains("set_id")
            || route_script_js.contains("'entities.")
            || route_script_js.contains("\"entities."),
        "`entities.*` / `set_id` bindings",
        &["entities"],
    );
    check(html_has_json_action_command(html), "JSON/object action commands", &["actions"]);
    check(
        html.contains(":srcdoc:") || required_plugins.contains("iframe"),
        "reactive `srcdoc` / `Html` node",
        &["iframe"],
    );
    check(!is_trusted, "untrusted route (not matched by `sandbox.trusted_routes`)", &["sandbox"]);
    check(
        html.contains("ae-transition="),
        "`ae-to` with `ae-transition` SPA transitions",
        &["spa"],
    );

    let mut extra_required: Vec<&String> = required_plugins
        .iter()
        .filter(|p| p.as_str() != "iframe" && p.as_str() != "sandbox")
        .collect();
    extra_required.sort();
    for p in extra_required {
        if !enabled_plugins.contains(p.as_str()) {
            errors.push(format!(
                "route '{route}' uses '{p}' feature, which requires plugin '{p}' (enable `web.plugins.{p}` in aether_app_config.json)"
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// `app_kind`, `sandbox.external_routes`, `auth` and `media` from the raw `aether_app_config.json`
/// (empty when the app has none), validated by `aether_common::app_policy`, `aether_common::auth`
/// and `aether_common::media`. An invalid policy fails the build: the
/// policy decides how far other origins' servers are believed, so it must never be guessed.
/// `mcp` and `sandbox.trusted_embeds` are validated here too
/// (`aether_common::mcp_config`), for the same reason: they decide which MCP servers embeds are
/// read from and which embeds are trusted.

/// The app's shared Brotli dictionary setting (`server.compression_dictionary`,
/// or the older `compression.dictionary`). Off unless configured: pages link
/// `/_aether/dict/aether_v1.dict` only when the build also writes it.
pub(super) fn compression_dictionary_setting(config: &serde_json::Value) -> Option<bool> {
    config
        .pointer("/server/compression_dictionary")
        .or_else(|| config.pointer("/compression/dictionary"))
        .and_then(|c| c.as_bool())
}

#[cfg(test)]
pub(super) fn load_app_policy(raw_config: &str) -> Result<AppPolicy, Box<dyn std::error::Error>> {
    load_app_policy_for(raw_config, aether_common::app_policy::Distribution::Default)
}

/// [`load_app_policy`] for `distribution`: a store build (`--distribution store`) applies
/// `sandbox.external_routes.store` and refuses a developer host that allows `"*"`.
pub(super) fn load_app_policy_for(
    raw_config: &str,
    distribution: aether_common::app_policy::Distribution,
) -> Result<AppPolicy, Box<dyn std::error::Error>> {
    use aether_common::app_policy::{AppKind, Distribution, ExternalTrust};
    use aether_common::endpoints::EndpointAuth;
    use layout_rust_proto::EndpointAuth as ProtoEndpointAuth;
    let config = if raw_config.trim().is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(raw_config)?
    };
    let policy = aether_common::app_policy::AppPolicy::from_config_for(&config, distribution)
        .map_err(|e| format!("aether_app_config.json: {e}"))?;
    let mut proto = AppPolicy::new();
    if distribution == Distribution::Store {
        eprintln!(
            "📦 App store build (`--distribution store`): foreign origins allowed in-app: {}",
            if policy.external_allow.is_empty() {
                "none".to_string()
            } else {
                policy.external_allow.join(", ")
            }
        );
    }
    if policy.app_kind == AppKind::DevHost {
        eprintln!(
            "⚠️  Building a developer host (`\"app_kind\": \"dev_host\"`): it opens other \
             developers' apps from QR codes and URLs, for developers rather than end users."
        );
        proto.set_app_kind(app_policy::AppKind::DevHost);
    }
    for origin in &policy.external_allow {
        proto.external_allow_mut().push(origin.as_str());
    }
    if policy.external_trust == ExternalTrust::PerOrigin {
        proto.set_external_trust(app_policy::ExternalTrust::PerOrigin);
    }
    if policy.allow_loopback_http {
        proto.set_allow_loopback_http(true);
    }
    let auth = aether_common::auth::AuthPolicy::from_app_config(&config)
        .map_err(|e| format!("aether_app_config.json: {e}"))?;
    proto.set_auth(match auth.mode {
        EndpointAuth::None => ProtoEndpointAuth::Unspecified,
        EndpointAuth::Cookie => ProtoEndpointAuth::Cookie,
        EndpointAuth::Bearer => ProtoEndpointAuth::Bearer,
        EndpointAuth::Session => ProtoEndpointAuth::Session,
    });
    for origin in &auth.origins {
        proto.auth_origins_mut().push(origin.as_str());
    }
    let media = aether_common::media::MediaPolicy::from_app_config(&config)
        .map_err(|e| format!("aether_app_config.json: {e}"))?;
    if media.is_enabled() {
        let mut m = proto.media_mut();
        m.set_background_audio(media.background_audio);
        m.set_pip(media.pip);
        for route in &media.remote_playback {
            m.remote_playback_mut().push(route.as_str());
        }
        m.set_cast_receiver_app_id(media.cast_receiver_app_id.as_str());
    }
    let notifications = aether_common::notifications::NotificationsPolicy::from_app_config(&config)
        .map_err(|e| format!("aether_app_config.json: {e}"))?;
    aether_common::mcp_config::McpConfig::from_app_config(&config)
        .map_err(|e| format!("aether_app_config.json: {e}"))?;
    if notifications.is_enabled() {
        let mut n = proto.notifications_mut();
        n.set_enabled(true);
        n.set_register_endpoint(notifications.register_endpoint.as_str());
        n.set_unregister_endpoint(notifications.unregister_endpoint.as_str());
        n.set_foreground(notifications.foreground.as_str());
        n.set_android_transport(notifications.android.transport.as_str());
        for ch in &notifications.android.channels {
            let mut ch_proto = repository_bundle_rust_proto::NotificationChannelPolicy::new();
            ch_proto.set_id(ch.id.as_str());
            ch_proto.set_name(ch.name.as_str());
            ch_proto.set_importance(ch.importance.as_str());
            ch_proto.set_description(ch.description.as_str());
            n.android_channels_mut().push(ch_proto);
        }
        n.set_web_vapid_public_key(notifications.web.vapid_public_key.as_str());
    }
    // The server actions native clients queue while offline (`offline.queue`,
    // STATE_SEMANTICS.md §6a). A developer host queues nothing.
    if policy.app_kind != AppKind::DevHost {
        let offline = aether_common::offline::OfflineWebConfig::from_app_config(&config);
        for pattern in &offline.queue {
            proto.offline_mut().queue_mut().push(pattern.as_str());
        }
    }
    Ok(proto)
}

/// Trust for an exported route, decided exactly as the server decides it
/// (`aether_web_ssr::route::is_route_trusted` over `sandbox.trusted_routes`),
/// so a static export and a live server never disagree about a route.
pub(super) fn is_route_trusted(route: &str, trusted_routes: &[String]) -> bool {
    aether_web_ssr::route::is_route_trusted(route, trusted_routes)
        || (!is_production_build() && aether_common::route::is_studio_framework_route(route))
}

/// Whether `node` or any node inside its subtree sets `media_remote_playback = true`
/// (STATE_SEMANTICS.md §23).
pub(super) fn node_uses_remote_playback(node: layout_rust_proto::UINodeView<'_>) -> bool {
    node.media_remote_playback() || node.children().iter().any(node_uses_remote_playback)
}

/// Whether `screen` has a node with `media_remote_playback = true`.
pub(super) fn screen_uses_remote_playback(screen: layout_rust_proto::UIScreenView<'_>) -> bool {
    screen.has_root() && node_uses_remote_playback(screen.root())
}

/// Records `MediaPolicy.remote_playback_used = true` on `policy` when any compiled screen sets
/// `media_remote_playback` and the app's `media` policy is enabled.
pub(super) fn record_remote_playback_usage<'a>(
    policy: &mut AppPolicy,
    screens: impl IntoIterator<Item = layout_rust_proto::UIScreenView<'a>>,
) -> bool {
    let used = screens.into_iter().any(screen_uses_remote_playback);
    if used && policy.has_media() {
        policy.media_mut().set_remote_playback_used(true);
    }
    used
}

#[cfg(test)]
mod mcp_config_tests {
    use super::*;

    #[test]
    fn a_valid_mcp_section_builds() {
        load_app_policy(
            r#"{
              "mcp": {
                "servers": {
                  "flights": {
                    "url": "https://flights.example.com/mcp",
                    "transport": "streamable_http",
                    "headers": { "X-Api-Version": "1" },
                    "auth": { "credential_provider": "flights" },
                    "uri_prefixes": ["ui://flights/"],
                    "formats": ["html"]
                  }
                },
                "embeds": {
                  "accepted_formats": ["html"],
                  "resolver": "server",
                  "cache_ttl_seconds": 300,
                  "max_concurrent": 4
                }
              },
              "sandbox": {
                "trusted_routes": ["index.tsx"],
                "trusted_embeds": [ { "server": "flights", "uris": ["ui://flights/*"] } ]
              }
            }"#,
        )
        .unwrap();
    }

    #[test]
    fn a_malformed_mcp_section_fails_the_build() {
        for (config, key) in [
            (r#"{"mcp": {"servers": {"s": {"url": "ftp://x"}}}}"#, "mcp.servers.s.url"),
            (
                r#"{"mcp": {"servers": {"s": {"url": "https://x/mcp", "headers": {"Cookie": "a"}}}}}"#,
                "Cookie",
            ),
            (r#"{"mcp": {"embeds": {"max_concurrent": 0}}}"#, "max_concurrent"),
            (
                r#"{"sandbox": {"trusted_embeds": [{"server": "nope", "uris": ["ui://x/*"]}]}}"#,
                "trusted_embeds",
            ),
        ] {
            let err = load_app_policy(config).unwrap_err().to_string();
            assert!(err.contains("aether_app_config.json") && err.contains(key), "{config}: {err}");
        }
    }
}
