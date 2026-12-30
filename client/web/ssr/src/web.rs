use crate::constants::*;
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

// client/web/ssr/src/web.rs
// Pure Protobuf High-Performance Web Document Assembly Engine for AetherUX

use repository_bundle_rust_proto::{
    ProtoWebLayoutTemplate, ProtoWebLayoutTemplateView, ProtoWebRepeaterSlot,
    ProtoWebRepeaterSlotView, ProtoWebRowPart, ProtoWebRowPartView, ProtoWebRowRead,
    ProtoWebRowReadView, ProtoWebRowTemplate, ProtoWebRowTemplateView, ProtoWebSlotFragment,
    ProtoWebStateSlot, ProtoWebStateSlotView,
};
use serde::{Deserialize, Serialize};

/// Normalizes an OS token (`"ios"`, `"macos"`, `"android"`, `"windows"`, `"chromeos"`, `"linux"`,
/// or aliases like `"mac"`, `"win"`, `"cros"`, `"ipados"`) to its canonical lowercase name.
pub fn normalize_os(raw: &str) -> Option<&'static str> {
    aether_style_kv::media::parse_media_os(raw).map(|o| o.as_str())
}

/// Resolves the canonical host OS (`"ios"` | `"android"` | `"macos"` | `"windows"` |
/// `"chromeos"` | `"linux"`) from HTTP `Sec-CH-UA-Platform` and `User-Agent` headers.
pub fn detect_os_from_headers(
    sec_ch_ua_platform: Option<&str>,
    user_agent: Option<&str>,
) -> Option<&'static str> {
    if let Some(ch) = sec_ch_ua_platform {
        let cleaned = ch.trim().trim_matches('"').trim();
        if let Some(os) = normalize_os(cleaned) {
            return Some(os);
        }
        let lower = cleaned.to_ascii_lowercase();
        if lower.contains("mac") {
            return Some("macos");
        } else if lower.contains("win") {
            return Some("windows");
        } else if lower.contains("chrome") || lower.contains("cros") {
            return Some("chromeos");
        } else if lower.contains("android") {
            return Some("android");
        } else if lower.contains("ios") || lower.contains("ipad") || lower.contains("iphone") {
            return Some("ios");
        } else if lower.contains("linux") {
            return Some("linux");
        }
    }
    if let Some(ua) = user_agent {
        let lower = ua.to_ascii_lowercase();
        if lower.contains("iphone")
            || lower.contains("ipad")
            || lower.contains("ipod")
            || lower.contains("ios")
        {
            return Some("ios");
        } else if lower.contains("android") {
            return Some("android");
        } else if lower.contains("cros") || lower.contains("chrome os") {
            return Some("chromeos");
        } else if lower.contains("macintosh") || lower.contains("mac os") {
            return Some("macos");
        } else if lower.contains("windows") || lower.contains("win64") || lower.contains("win32") {
            return Some("windows");
        } else if lower.contains("linux") {
            return Some("linux");
        }
    }
    None
}

/// How pages load one plugin (`WebHeadConfig::plugins`): resolved from the app's
/// `web.plugins` by `aether_runtime_plan::resolve`, which the runtime builder,
/// the server and `aether_bundler` share, so the bundle and the head agree.
pub use aether_runtime_plan::PluginDetails;

#[derive(Default, Clone, Debug)]
pub struct WebHeadImportMapCache(
    std::sync::Arc<std::sync::OnceLock<(String, Vec<String>, Option<String>)>>,
);

impl PartialEq for WebHeadImportMapCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}
impl Eq for WebHeadImportMapCache {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebHeadConfig {
    #[serde(default = "default_true")]
    pub open_graph: bool,
    #[serde(default = "default_true")]
    pub twitter: bool,
    #[serde(default = "default_true")]
    pub canonical: bool,
    #[serde(default = "default_true")]
    pub favicons: bool,
    /// The icon files the app ships, which `favicons` links to. `None` (a
    /// caller that has not looked) links all three; the bundler and the
    /// server fill it in from the app's source directory
    /// ([`IconAssets::detect`]), so a page never links an icon that 404s.
    #[serde(skip)]
    pub icon_assets: Option<IconAssets>,
    /// The `og:image` for pages that don't name their own. No default: an
    /// image URL nobody serves is worse than none.
    #[serde(default)]
    pub og_image: Option<String>,
    /// `web.head.qr_decoder`: the URL of a QR decoder script exposing jsQR's
    /// `jsQR(data, width, height)` global, for browsers without `BarcodeDetector`
    /// (Safari, Firefox). Full pages carry it in `__AE_SYSTEM__`; the runtime loads it only
    /// on such a browser, on the first scan. `None` leaves those browsers with
    /// `CameraUnavailable`.
    #[serde(default)]
    pub qr_decoder: Option<String>,
    #[serde(skip)]
    pub supported_locales: Vec<String>,
    /// The app's default locale (`i18n.default_locale`).
    #[serde(skip)]
    pub default_locale: String,
    /// Whether page URLs carry the locale as a path prefix
    /// (`i18n.url_strategy: "prefix"`) rather than `?lang=`.
    #[serde(skip)]
    pub locale_url_prefix: bool,
    /// With `locale_url_prefix`, whether the default locale is prefixed too.
    #[serde(skip)]
    pub prefix_default_locale: bool,
    /// The locales this page actually exists in, when that is narrower than
    /// `supported_locales` (a localized Markdown page translated into only
    /// some locales). `hreflang` alternates then list only these, and a page
    /// rendered in a locale outside the list -- the default-locale original
    /// served as a fallback -- canonicalizes to the default-locale URL and
    /// advertises no alternates. `None` means every supported locale.
    #[serde(skip)]
    pub page_locales: Option<Vec<String>>,
    /// Whether this route is backed by a Markdown source file and supports
    /// `?format=md` / `Accept: text/markdown` content negotiation. When true,
    /// `<link rel="alternate" type="text/markdown" href="...?format=md">` is
    /// emitted in `<head>`.
    #[serde(skip)]
    pub markdown_alternate: bool,
    #[serde(default)]
    pub plugins: std::collections::BTreeMap<String, PluginDetails>,
    /// URL of the app's compiled `src/host_functions/web.ts`
    /// (`/_aether/scripts/host_functions.<hash>.js`), which full pages load
    /// after the runtime. Only top-level pages: a sandbox frame never
    /// renders this head, so untrusted route code never runs beside it.
    #[serde(skip)]
    pub host_functions_script: Option<String>,
    /// URLs of staged native-view package `web.host_functions` scripts
    /// (`/native_views/<Component>/<rel>.js`) from `dist/native_views/native_views.json`.
    /// Loaded on full pages as deferred classic scripts after the runtime and
    /// before `host_functions_script` so app overrides win and routes that do
    /// not mount the view element still receive its package host functions.
    #[serde(skip)]
    pub package_host_functions_scripts: Vec<String>,
    /// The app's credential policy as JSON (`{"mode":"bearer","origins":[..]}`,
    /// `aether_common::auth`), which full pages carry as the `__AE_AUTH__` JSON
    /// tag for the runtime's credential attachment. `None` (no `auth`
    /// configured) emits nothing. Like `host_functions_script`, set by the
    /// server and the bundler from the app's config, never from route content.
    #[serde(skip)]
    pub auth_policy_json: Option<String>,
    /// The app's media policy as JSON (`aether_common::media`), which full pages carry as the
    /// `__AE_MEDIA__` JSON tag; the media plugin clamps every node to it (STATE_SEMANTICS.md
    /// §23). `None` (no capability enabled) emits nothing. Set like `auth_policy_json`.
    #[serde(skip)]
    pub media_policy_json: Option<String>,
    /// The app's notifications policy as JSON (`aether_common::notifications`), which full pages
    /// carry as the `__AE_NOTIFICATIONS__` JSON tag (STATE_SEMANTICS.md §25). `None` (no
    /// `notifications` configured) emits nothing. Set like `auth_policy_json`.
    #[serde(skip)]
    pub notifications_policy_json: Option<String>,
    /// URL of the app's offline web bundle (`/_aether/bundles/bundle.web.<hash>.json`),
    /// which full pages carry as the `__AE_BUNDLE_URL__` JSON tag for the offline plugin.
    #[serde(skip)]
    pub bundle_url: Option<String>,
    /// The app's web offline options as JSON
    /// (`aether_common::offline::OfflineWebConfig::page_json`), which full pages carry as the
    /// `__AE_OFFLINE_CONFIG__` JSON tag; the offline plugin registers the offline Service
    /// Worker from it. `None` (worker not enabled) emits nothing. Set like `auth_policy_json`.
    #[serde(skip)]
    pub offline_config_json: Option<String>,
    /// Whether full pages link the web app manifest (`<link rel="manifest"
    /// href="/site.webmanifest">`), for an app with `offline.pwa`.
    #[serde(skip)]
    pub web_app_manifest: bool,
    /// The app's `base_path` (`sys.base_path`), which full pages carry in
    /// `__AE_SYSTEM__` so the runtime puts route and asset URLs under it. Set
    /// by the server and the bundler from the app's config.
    #[serde(skip)]
    pub base_path: String,
    /// `sys.url_style`: `"html"` when the address bar shows `<route>.html` (a
    /// plain static host), else clean (`""` / `"clean"`). Set like `base_path`.
    #[serde(skip)]
    pub url_style: String,
    /// The URL the runtime and its lazy chunks are served under (the
    /// directory `aether_runtime_builder` wrote): `/_aether/scripts` for an
    /// app, `/_aether/studio/scripts` for Aether Studio. Empty means the app's.
    #[serde(skip)]
    pub scripts_base: String,
    #[serde(skip)]
    pub import_map_cache: WebHeadImportMapCache,
    /// `web.platform_style` (STATE_SEMANTICS.md §30.4): `"material"` or `"apple"` pins the
    /// page's motion family, written as `data-ae-platform-style` on `<html>`; anything else
    /// (`"auto"`, the default) leaves it to the head script, which follows the host OS.
    #[serde(skip)]
    pub platform_style: String,
}

impl Default for WebHeadConfig {
    fn default() -> Self {
        Self {
            open_graph: true,
            twitter: true,
            canonical: true,
            favicons: true,
            icon_assets: None,
            og_image: None,
            qr_decoder: None,
            supported_locales: Vec::new(),
            default_locale: String::new(),
            locale_url_prefix: false,
            prefix_default_locale: false,
            page_locales: None,
            markdown_alternate: false,
            plugins: std::collections::BTreeMap::new(),
            host_functions_script: None,
            package_host_functions_scripts: Vec::new(),
            auth_policy_json: None,
            media_policy_json: None,
            notifications_policy_json: None,
            bundle_url: None,
            offline_config_json: None,
            web_app_manifest: false,
            base_path: String::new(),
            url_style: String::new(),
            scripts_base: String::new(),
            import_map_cache: WebHeadImportMapCache::default(),
            platform_style: String::new(),
        }
    }
}

/// The URL an app's runtime and lazy chunks are served under.
pub const APP_SCRIPTS_BASE: &str = "/_aether/scripts";

impl WebHeadConfig {
    /// The `<html>` attribute pinning the page's platform style, when `web.platform_style`
    /// names one (§30.4).
    pub fn platform_style_attr(&self) -> &'static str {
        match self.platform_style.as_str() {
            "material" => " data-ae-platform-style=\"material\"",
            "apple" => " data-ae-platform-style=\"apple\"",
            _ => "",
        }
    }

    /// `<scripts_base>/<rel>`: a runtime file's URL path.
    pub fn script_path(&self, rel: &str) -> String {
        let base = if self.scripts_base.is_empty() { APP_SCRIPTS_BASE } else { &self.scripts_base };
        format!("{}/{rel}", base.trim_end_matches('/'))
    }

    /// A lazy plugin chunk's URL path (`plugins/<name>.<hash>.js`).
    pub fn plugin_chunk_path(&self, name: &str, details: &PluginDetails) -> String {
        match &details.hash {
            Some(h) if !h.is_empty() => self.script_path(&format!("plugins/{name}.{h}.js")),
            _ => self.script_path(&format!("plugins/{name}.js")),
        }
    }

    #[inline]
    pub fn import_map_and_origins(&self) -> &(String, Vec<String>, Option<String>) {
        self.import_map_cache.0.get_or_init(|| {
            if self.plugins.is_empty() {
                return (String::new(), Vec::new(), None);
            }
            let mut import_map: std::collections::BTreeMap<String, String> =
                std::collections::BTreeMap::new();
            for (name, details) in &self.plugins {
                for (specifier, url) in &details.imports {
                    import_map.insert(specifier.clone(), url.clone());
                }
                if details.load == "lazy" {
                    let chunk_path = self.plugin_chunk_path(name, details);
                    import_map.insert(
                        format!("aether/plugins/{}", name),
                        crate::url_base::asset_url(&chunk_path).into_owned(),
                    );
                }
            }
            if import_map.is_empty() {
                return (String::new(), Vec::new(), None);
            }
            let mut origins = Vec::new();
            // Compact JSON: the map is on every page of the app, and DevTools
            // pretty-prints it on inspection anyway. It is not narrowed to
            // the plugins this route uses: a document honors only the import
            // map it booted with, and client-side navigation later resolves
            // bare specifiers (`aether/plugins/sandbox` for an untrusted
            // route, `aether/plugins/grpc`) through it.
            let mut import_body = String::from("{\"imports\":{");
            let mut first = true;
            for (k, v) in &import_map {
                if !first {
                    import_body.push(',');
                }
                first = false;
                import_body.push_str(&crate::js::quote(k));
                import_body.push(':');
                import_body.push_str(&crate::js::quote(v));
                if let Some(origin) = crate::csp::url_origin(v) {
                    if !origins.contains(&origin) {
                        origins.push(origin);
                    }
                }
            }
            import_body.push_str("}}");
            let csp_hash = crate::csp::script_hash_source(&import_body);
            let mut tag = String::with_capacity(import_body.len() + 40);
            tag.push_str("  <script type=\"importmap\">");
            tag.push_str(&import_body);
            tag.push_str("</script>\n");
            (tag, origins, Some(csp_hash))
        })
    }
}

/// The preview runtime (`client/web/runtime:compile_preview_runtime`): what a
/// page renders with when its caller passes no runtime -- previews, tools and
/// tests. App pages always pass the app's own runtime.
const AETHERUX_JS_RUNTIME: &str = include_str!(env!("AETHER_JS_PATH"));


/// Which of the icons a page head can link the app serves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconAssets {
    /// `/favicon.svg`.
    pub svg: bool,
    /// `/favicon.ico`.
    pub ico: bool,
    /// `/apple-touch-icon.png`.
    pub apple_touch: bool,
}

impl IconAssets {
    /// Every icon: what a head config that has not looked links.
    pub const ALL: IconAssets = IconAssets { svg: true, ico: true, apple_touch: true };

    /// The icons the bundler's icon pipeline serves for an app whose sources
    /// are in `src_dir`: `icon.svg` generates all three, otherwise a
    /// `favicon.svg` and a `favicon.ico` are copied through as they are.
    pub fn detect(src_dir: &std::path::Path) -> IconAssets {
        if src_dir.join("icon.svg").is_file() {
            return IconAssets::ALL;
        }
        IconAssets {
            svg: src_dir.join("favicon.svg").is_file(),
            ico: src_dir.join("favicon.ico").is_file(),
            apple_touch: false,
        }
    }

    /// The `<link>` tags for these icons, one indented line each.
    pub fn link_tags(self) -> String {
        let mut out = String::new();
        let href = |path: &str| crate::escape_html(&crate::url_base::asset_url(path));
        if self.svg {
            out.push_str("  <link rel=\"icon\" href=\"");
            out.push_str(&href("/favicon.svg"));
            out.push_str("\" type=\"image/svg+xml\">\n");
        }
        if self.ico {
            // The legacy ICO is the fallback only beside an SVG.
            let rel = if self.svg { "alternate icon" } else { "icon" };
            out.push_str("  <link rel=\"");
            out.push_str(rel);
            out.push_str("\" href=\"");
            out.push_str(&href("/favicon.ico"));
            out.push_str("\">\n");
        }
        if self.apple_touch {
            out.push_str("  <link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"");
            out.push_str(&href("/apple-touch-icon.png"));
            out.push_str("\">\n");
        }
        out
    }
}

/// Format W3C Server-Timing header (durations in milliseconds with 2 decimal places).
pub fn format_server_timing(
    ssr_us: u64,
    resolve_us: u64,
    compile_us: u64,
    io_us: u64,
    cache_tier: Option<&str>,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(128);
    if let Some(tier_desc) = cache_tier {
        if !tier_desc.is_empty() {
            out.push_str("cache;desc=\"");
            out.push_str(tier_desc);
            out.push_str("\", ");
        }
    }
    let _ = write!(
        out,
        "io;dur={:.2};desc=\"Disk I/O\", compile;dur={:.2};desc=\"JIT Compile\", resolve;dur={:.2};desc=\"Cache Resolve\", ssr;dur={:.2};desc=\"Web SSR\"",
        io_us as f64 / 1000.0,
        compile_us as f64 / 1000.0,
        resolve_us as f64 / 1000.0,
        ssr_us as f64 / 1000.0,
    );
    out
}

/// Format RFC 9211 Cache-Status structured header as a static string reference (zero-alloc).
pub fn format_cache_status_str(tier: u8, sub_tier: Option<&str>) -> &'static str {
    match tier {
        1 => match sub_tier {
            Some("Server Disk") => "\"AetherServer\"; hit; detail=\"Server Disk\"",
            Some("JIT Compiler") => "\"AetherServer\"; hit; detail=\"JIT Compiler\"",
            _ => "\"AetherServer\"; hit; detail=\"Server Memory\"",
        },
        2 => "\"AetherServer\"; hit; detail=\"Server Disk\"",
        3 => "\"AetherServer\"; fwd=uri-miss; detail=\"JIT Compiler\"",
        _ => "\"AetherServer\"; hit; detail=\"Static CDN File\"",
    }
}

/// Format RFC 9211 Cache-Status structured header.
pub fn format_cache_status(tier: u8, sub_tier: Option<&str>) -> String {
    format_cache_status_str(tier, sub_tier).to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FragmentTiming {
    Eager,
    Streamed,
    Deferred,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SlotFragment {
    pub slot_id: String,
    pub html_content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<FragmentTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeater_key: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Helper function to format the canonical URL for an application stylesheet.
pub fn format_styles_url(styles_hash: &str) -> String {
    let clean = styles_hash.trim();
    if clean.is_empty() {
        "".to_string()
    } else if clean.starts_with('/') {
        crate::url_base::asset_url(clean).into_owned()
    } else {
        crate::url_base::asset_url(&format!("/_aether/styles/aether.{}.css", clean)).into_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HtmlSlotKind {
    /// Text content between `<!--ae-s:id:key-->` and `<!--/ae-s:id-->`.
    /// When the state value is empty, emits `" "` so the slot remains non-empty.
    TextBody,
    /// Content inside `<textarea ...>{val}</textarea>`.
    TextareaBody,
    /// ` value="{escaped}"` attribute on `<input ... />` or `<input type="range" ... />`.
    InputValueAttr,
    /// ` aria-checked="true"` or ` aria-checked="false"` on `<button role="switch" ...>`.
    SwitchAriaChecked,
    /// ` checked` or `""` on `<input type="checkbox" ... />`.
    CheckboxChecked,
    /// ` checked` or `""` on `<input type="radio" ... />`, matching `option_value` if non-empty.
    RadioChecked { option_value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlSlot {
    pub start: usize,
    pub end: usize,
    pub state_key: String,
    pub kind: HtmlSlotKind,
}

impl HtmlSlot {
    pub fn evaluate<'a>(&self, state: &'a serde_json::Value) -> Option<std::borrow::Cow<'a, str>> {
        let val_str = crate::expr::lookup_state_scalar_cow(state, &self.state_key)?;
        Some(match &self.kind {
            HtmlSlotKind::TextBody => {
                if val_str.is_empty() {
                    std::borrow::Cow::Borrowed(" ")
                } else {
                    match val_str {
                        std::borrow::Cow::Borrowed(s) => html_escape_cow(s),
                        std::borrow::Cow::Owned(s) => std::borrow::Cow::Owned(html_escape(&s)),
                    }
                }
            }
            HtmlSlotKind::TextareaBody => match val_str {
                std::borrow::Cow::Borrowed(s) => html_escape_cow(s),
                std::borrow::Cow::Owned(s) => std::borrow::Cow::Owned(html_escape(&s)),
            },
            HtmlSlotKind::InputValueAttr => {
                if val_str.is_empty() {
                    std::borrow::Cow::Borrowed("")
                } else {
                    std::borrow::Cow::Owned(format!(" value=\"{}\"", html_escape_cow(&val_str)))
                }
            }
            HtmlSlotKind::SwitchAriaChecked => {
                let is_checked = val_str == "true" || val_str == "1";
                std::borrow::Cow::Borrowed(if is_checked {
                    " aria-checked=\"true\""
                } else {
                    " aria-checked=\"false\""
                })
            }
            HtmlSlotKind::CheckboxChecked => {
                let is_checked = val_str == "true" || val_str == "1";
                std::borrow::Cow::Borrowed(if is_checked { " checked" } else { "" })
            }
            HtmlSlotKind::RadioChecked { option_value } => {
                let is_checked = if !option_value.is_empty() {
                    val_str.as_ref() == option_value.as_str()
                } else {
                    val_str == "true" || val_str == "1"
                };
                std::borrow::Cow::Borrowed(if is_checked { " checked" } else { "" })
            }
        })
    }

    pub fn to_proto(&self) -> ProtoWebStateSlot {
        let mut p = ProtoWebStateSlot::new();
        p.set_start(self.start as u32);
        p.set_end(self.end as u32);
        p.set_state_key(self.state_key.clone());
        match &self.kind {
            HtmlSlotKind::TextBody => p.set_kind(0),
            HtmlSlotKind::TextareaBody => p.set_kind(1),
            HtmlSlotKind::InputValueAttr => p.set_kind(2),
            HtmlSlotKind::SwitchAriaChecked => p.set_kind(3),
            HtmlSlotKind::CheckboxChecked => p.set_kind(4),
            HtmlSlotKind::RadioChecked { option_value } => {
                p.set_kind(5);
                p.set_option_value(option_value.clone());
            }
        }
        p
    }

    pub fn from_proto_view(v: ProtoWebStateSlotView<'_>) -> Self {
        let kind = match v.kind() {
            1 => HtmlSlotKind::TextareaBody,
            2 => HtmlSlotKind::InputValueAttr,
            3 => HtmlSlotKind::SwitchAriaChecked,
            4 => HtmlSlotKind::CheckboxChecked,
            5 => HtmlSlotKind::RadioChecked { option_value: v.option_value().to_string() },
            _ => HtmlSlotKind::TextBody,
        };
        HtmlSlot {
            start: v.start() as usize,
            end: v.end() as usize,
            state_key: v.state_key().to_string(),
            kind,
        }
    }
}

#[inline]
pub fn shift_slots_after(slots: &mut [HtmlSlot], from_byte: usize, delta: isize) {
    if delta == 0 {
        return;
    }
    for slot in slots {
        if slot.start >= from_byte {
            slot.start = (slot.start as isize + delta) as usize;
            slot.end = (slot.end as isize + delta) as usize;
        }
    }
}

/// Pre-computed byte-offset repeater slot in `shell_root_html` for Phase 2
/// zero-UPB repeater row stamping via pre-recorded [`crate::html::row_template::RowTemplate`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct RepeaterSlot {
    pub rows_start: usize,
    pub rows_end: usize,
    pub total_attr_span: Option<(usize, usize)>,
    pub items_state_key: String,
    pub item_var_name: String,
    pub index_var_name: String,
    pub filter_spec: Option<crate::FilterSpec>,
    pub window: Option<crate::lazy_scroll::RepeaterWindow>,
    pub templates: Vec<crate::html::row_template::RowTemplate>,
}

#[inline]
pub fn shift_repeater_slots_after(slots: &mut [RepeaterSlot], from_byte: usize, delta: isize) {
    if delta == 0 {
        return;
    }
    for slot in slots {
        if slot.rows_start >= from_byte {
            slot.rows_start = (slot.rows_start as isize + delta) as usize;
            slot.rows_end = (slot.rows_end as isize + delta) as usize;
        }
        if let Some((ref mut ts, ref mut te)) = slot.total_attr_span {
            if *ts >= from_byte {
                *ts = (*ts as isize + delta) as usize;
                *te = (*te as isize + delta) as usize;
            }
        }
    }
}

impl RepeaterSlot {
    fn is_pure_compiled_expr(ce: &crate::expr::CompiledExpr) -> bool {
        match ce {
            crate::expr::CompiledExpr::Const(_) | crate::expr::CompiledExpr::Path(_) => true,
            crate::expr::CompiledExpr::Cond { cond, cond_fallback, t_branch, f_branch } => {
                (cond_fallback.is_none() || matches!(**cond, crate::expr::CompiledExpr::Path(_)))
                    && Self::is_pure_compiled_expr(cond)
                    && Self::is_pure_compiled_expr(t_branch)
                    && Self::is_pure_compiled_expr(f_branch)
            }
            crate::expr::CompiledExpr::Eq { left, right, .. }
            | crate::expr::CompiledExpr::Cmp { left, right, .. } => {
                Self::is_pure_compiled_expr(left) && Self::is_pure_compiled_expr(right)
            }
            crate::expr::CompiledExpr::Not { arg, arg_fallback } => {
                (arg_fallback.is_none() || matches!(**arg, crate::expr::CompiledExpr::Path(_)))
                    && Self::is_pure_compiled_expr(arg)
            }
            crate::expr::CompiledExpr::Fallback(_) => false,
        }
    }

    fn references_sys_state(&self) -> bool {
        if self.items_state_key == "sys" || self.items_state_key.starts_with("sys.") {
            return true;
        }
        if self
            .filter_spec
            .as_ref()
            .is_some_and(|f| f.query_key == "sys" || f.query_key.starts_with("sys."))
        {
            return true;
        }
        self.templates.iter().any(|t| {
            t.plan
                .paths
                .iter()
                .any(|p| p.clean == "sys" || p.clean.starts_with("sys.") || p.is_plat_ident)
                || !t.plan.exprs.iter().all(|e| e.as_ref().is_some_and(Self::is_pure_compiled_expr))
        })
    }

    fn is_unchanged_from_default(
        &self,
        state: &serde_json::Value,
        default_state: &serde_json::Value,
        outer_cache: &[Vec<Option<crate::expr::EvalScalar<'_>>>],
    ) -> bool {
        if crate::html::proto_util::lookup_state_key(state, &self.items_state_key)
            != crate::html::proto_util::lookup_state_key(default_state, &self.items_state_key)
        {
            return false;
        }
        if let Some(ref f) = self.filter_spec {
            if crate::lazy_scroll::active_filter_query(Some(f), state)
                != crate::lazy_scroll::active_filter_query(Some(f), default_state)
            {
                return false;
            }
        }
        let mut default_outer = Vec::new();
        for (t, outer) in self.templates.iter().zip(outer_cache.iter()) {
            t.plan.precompute_outer(Some(default_state), &mut default_outer);
            if outer.len() != default_outer.len()
                || outer.iter().zip(default_outer.iter()).any(|(a, b)| match (a, b) {
                    (Some(x), Some(y)) => x.with_str(|sx| y.with_str(|sy| sx != sy)),
                    (None, None) => false,
                    _ => true,
                })
            {
                return false;
            }
            if !t.plan.exprs.iter().all(|e| e.as_ref().is_some_and(Self::is_pure_compiled_expr)) {
                let is_ignored_key = |k: &str, v: &serde_json::Value| {
                    k == "diagnostics"
                        || k == "__i18n_messages"
                        || k == "__i18n_screen_locale"
                        || (k == "sys"
                            && v.is_object()
                            && (v.get("theme").is_some()
                                || v.get("platform").is_some()
                                || v.get("os").is_some()
                                || v.get("locale").is_some()
                                || v.get("dir").is_some()))
                };
                let same_non_diag = match (state.as_object(), default_state.as_object()) {
                    (Some(so), Some(do_)) => {
                        so.iter()
                            .filter(|(k, v)| !is_ignored_key(k.as_str(), v))
                            .all(|(k, v)| do_.get(k) == Some(v))
                            && do_
                                .iter()
                                .filter(|(k, v)| !is_ignored_key(k.as_str(), v))
                                .all(|(k, _)| so.contains_key(k))
                    }
                    _ => state == default_state,
                };
                if !same_non_diag {
                    return false;
                }
            }
        }
        true
    }

    pub fn to_proto(&self) -> ProtoWebRepeaterSlot {
        let mut p = ProtoWebRepeaterSlot::new();
        p.set_rows_start(self.rows_start as u32);
        p.set_rows_end(self.rows_end as u32);
        if let Some((ts, te)) = self.total_attr_span {
            p.set_has_total_attr_span(true);
            p.set_total_attr_start(ts as u32);
            p.set_total_attr_end(te as u32);
        }
        p.set_items_state_key(self.items_state_key.clone());
        p.set_item_var_name(self.item_var_name.clone());
        p.set_index_var_name(self.index_var_name.clone());
        if let Some(ref f) = self.filter_spec {
            p.set_filter_present(true);
            let mut rf = layout_rust_proto::FilterInfo::new();
            rf.set_query_state_key(f.query_key.clone());
            for field in &f.fields {
                rf.match_fields_mut().push(field.clone());
            }
            rf.set_match_mode(f.match_mode);
            rf.set_max_results(f.max_results as i32);
            p.set_filter(rf);
        }
        if let Some(w) = self.window {
            p.set_window_present(true);
            p.set_window(w.window as u32);
            p.set_item_weight(w.item_weight);
            p.set_virtualized(w.virtualized);
        }
        for tmpl in &self.templates {
            p.templates_mut().push(row_template_to_proto(tmpl));
        }
        p
    }

    pub fn from_proto_view(v: ProtoWebRepeaterSlotView<'_>) -> Self {
        let total_attr_span = if v.has_total_attr_span() {
            Some((v.total_attr_start() as usize, v.total_attr_end() as usize))
        } else {
            None
        };
        let filter_spec = if v.filter_present() {
            let f = v.filter();
            Some(crate::FilterSpec {
                query_key: f.query_state_key().to_str().unwrap_or("").to_string(),
                fields: f
                    .match_fields()
                    .iter()
                    .map(|s| s.to_str().unwrap_or("").to_string())
                    .collect(),
                match_mode: f.match_mode(),
                max_results: f.max_results().max(0) as usize,
            })
        } else {
            None
        };
        let window = if v.window_present() {
            Some(crate::lazy_scroll::RepeaterWindow {
                window: v.window() as usize,
                item_weight: v.item_weight(),
                virtualized: v.virtualized(),
            })
        } else {
            None
        };
        let templates = v.templates().iter().map(row_template_from_proto_view).collect();
        RepeaterSlot {
            rows_start: v.rows_start() as usize,
            rows_end: v.rows_end() as usize,
            total_attr_span,
            items_state_key: v.items_state_key().to_string(),
            item_var_name: v.item_var_name().to_string(),
            index_var_name: v.index_var_name().to_string(),
            filter_spec,
            window,
            templates,
        }
    }
}

fn slot_escape_to_u32(esc: Option<crate::html::row_template::SlotEscape>) -> u32 {
    match esc {
        None => 0,
        Some(crate::html::row_template::SlotEscape::Html) => 1,
        Some(crate::html::row_template::SlotEscape::Url) => 2,
        Some(crate::html::row_template::SlotEscape::ImageUrl) => 3,
    }
}

fn slot_escape_from_u32(v: u32) -> Option<crate::html::row_template::SlotEscape> {
    match v {
        1 => Some(crate::html::row_template::SlotEscape::Html),
        2 => Some(crate::html::row_template::SlotEscape::Url),
        3 => Some(crate::html::row_template::SlotEscape::ImageUrl),
        _ => None,
    }
}

fn row_template_to_proto(t: &crate::html::row_template::RowTemplate) -> ProtoWebRowTemplate {
    let mut pt = ProtoWebRowTemplate::new();
    for read in &t.reads {
        let mut pr = ProtoWebRowRead::new();
        match read {
            crate::html::row_template::RowRead::Eval { expr, value, slot } => {
                pr.set_kind(0);
                pr.set_expr(expr.as_view().to_owned());
                if let Some(ref val) = value {
                    pr.set_value_present(true);
                    pr.set_value(val.clone());
                }
                pr.set_slot_escape(slot_escape_to_u32(*slot));
            }
            crate::html::row_template::RowRead::Text {
                bind,
                plan: _,
                raw,
                prefix,
                bind_key,
                value,
                suffix,
                transparent,
            } => {
                pr.set_kind(1);
                if let Some(ref b) = bind {
                    pr.set_value_present(true);
                    pr.set_expr(b.as_view().to_owned());
                }
                if let Some(ref r) = raw {
                    pr.set_raw_present(true);
                    pr.set_raw(r.clone());
                }
                pr.set_prefix(prefix.clone());
                if let Some(ref bk) = bind_key {
                    pr.set_bind_key_present(true);
                    pr.set_bind_key(bk.clone());
                }
                pr.set_value(value.clone());
                pr.set_suffix(suffix.clone());
                pr.set_transparent(*transparent);
            }
        }
        pt.reads_mut().push(pr);
    }
    for part in &t.parts {
        let mut pp = ProtoWebRowPart::new();
        match part {
            crate::html::row_template::RowPart::Static(s) => {
                pp.set_kind(0);
                pp.set_text(s.clone());
            }
            crate::html::row_template::RowPart::ItemIndex => {
                pp.set_kind(1);
            }
            crate::html::row_template::RowPart::Slot(idx) => {
                pp.set_kind(2);
                pp.set_slot_index(*idx as u32);
            }
        }
        pt.parts_mut().push(pp);
    }
    pt
}

fn row_template_from_proto_view(
    v: ProtoWebRowTemplateView<'_>,
) -> crate::html::row_template::RowTemplate {
    let reads = v
        .reads()
        .iter()
        .map(|pr: ProtoWebRowReadView<'_>| {
            if pr.kind() == 1 {
                let bind = if pr.value_present() { Some(pr.expr().to_owned()) } else { None };
                let plan =
                    crate::expr::TextSlotPlan::new(bind.as_ref().map(|b| b.as_view()).as_ref());
                crate::html::row_template::RowRead::Text {
                    bind,
                    plan,
                    raw: if pr.raw_present() { Some(pr.raw().to_string()) } else { None },
                    prefix: pr.prefix().to_string(),
                    bind_key: if pr.bind_key_present() {
                        Some(pr.bind_key().to_string())
                    } else {
                        None
                    },
                    value: pr.value().to_string(),
                    suffix: pr.suffix().to_string(),
                    transparent: pr.transparent(),
                }
            } else {
                crate::html::row_template::RowRead::Eval {
                    expr: pr.expr().to_owned(),
                    value: if pr.value_present() { Some(pr.value().to_string()) } else { None },
                    slot: slot_escape_from_u32(pr.slot_escape()),
                }
            }
        })
        .collect();
    let parts = v
        .parts()
        .iter()
        .map(|pp: ProtoWebRowPartView<'_>| match pp.kind() {
            1 => crate::html::row_template::RowPart::ItemIndex,
            2 => crate::html::row_template::RowPart::Slot(pp.slot_index() as usize),
            _ => crate::html::row_template::RowPart::Static(pp.text().to_string()),
        })
        .collect();
    crate::html::row_template::RowTemplate::new(reads, parts)
}

#[cfg(test)]
#[path = "web_tests.rs"]
mod tests;
#[path = "web_artifacts.rs"]
mod web_artifacts;
#[path = "web_chunks.rs"]
mod web_chunks;
#[path = "web_head.rs"]
mod web_head;

pub use web_artifacts::*;
pub use web_chunks::*;
pub use web_head::*;
