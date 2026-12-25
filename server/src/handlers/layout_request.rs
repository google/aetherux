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

//! Request negotiation for layout requests: query, cookies, ETags, trust headers and screen pins.

use super::*;

/// Finishes artifacts rendered for a route the server has decided is
/// `is_route_trusted`: the renderer already applied the decision (it was
/// passed in at render time), so this only records it, fills the prefetch
/// default and makes sure the root carries `ae-trusted` when the layout was
/// assembled by a path that does not add it. Idempotent.
pub(crate) fn apply_route_trust(
    artifacts: &mut aether_web_ssr::CanonicalLayoutArtifacts,
    is_route_trusted: bool,
) {
    artifacts.is_trusted = is_route_trusted;
    if !is_route_trusted {
        artifacts.script_urls = None;
    }
    let app_cfg = crate::config::get_cached_app_config();
    artifacts.allowed_rpcs = app_cfg.sandbox.allowed_rpc.clone();
    if artifacts.prefetch.is_none() {
        artifacts.prefetch = Some(app_cfg.get_prefetch_mode().to_string());
    }
    let trusted_search = format!("{ATTR_TRUSTED}=");
    let id_root_dq = format!(r#"id="{ID_ROOT}""#);
    let id_root_sq = format!(r#"id='{ID_ROOT}'"#);
    let trusted_attr_str = format!(r#" {ATTR_TRUSTED}="true""#);
    if is_route_trusted {
        if !artifacts.shell_root_html.contains(&trusted_search) {
            if let Some(idx) = artifacts.shell_root_html.find(&id_root_dq) {
                let insert_at = idx + id_root_dq.len();
                artifacts.shell_root_html.insert_str(insert_at, &trusted_attr_str);
                aether_web_ssr::web::shift_slots_after(
                    &mut artifacts.state_slots,
                    insert_at,
                    trusted_attr_str.len() as isize,
                );
                aether_web_ssr::web::shift_repeater_slots_after(
                    &mut artifacts.repeater_slots,
                    insert_at,
                    trusted_attr_str.len() as isize,
                );
            } else if let Some(idx) = artifacts.shell_root_html.find(&id_root_sq) {
                let insert_at = idx + id_root_sq.len();
                artifacts.shell_root_html.insert_str(insert_at, &trusted_attr_str);
                aether_web_ssr::web::shift_slots_after(
                    &mut artifacts.state_slots,
                    insert_at,
                    trusted_attr_str.len() as isize,
                );
                aether_web_ssr::web::shift_repeater_slots_after(
                    &mut artifacts.repeater_slots,
                    insert_at,
                    trusted_attr_str.len() as isize,
                );
            }
        }
    }
    let _ = artifacts.default_state_strings();
}

/// Precomputed artifacts are reusable only if they were rendered under the
/// same trust decision the server is using now, for the app's default locale,
/// and carry the screen's pinned language and direction; the decision shapes
/// the markup itself (frame sandboxes and SSR slot values), not just a flag on
/// it. A mismatch -- the configuration changed since the cache was warmed, a
/// bundle was built under another configuration or without the screen's pins,
/// or the request negotiated a non-default locale -- is a cache miss.
pub(super) fn reusable_artifacts(
    cached: Option<std::sync::Arc<aether_web_ssr::CanonicalLayoutArtifacts>>,
    is_route_trusted: bool,
    is_default_locale: bool,
    pins: &ScreenPins,
) -> Option<std::sync::Arc<aether_web_ssr::CanonicalLayoutArtifacts>> {
    cached.filter(|art| {
        art.is_trusted == is_route_trusted
            && art.allowed_rpcs == crate::config::get_cached_app_config().sandbox.allowed_rpc
            && is_default_locale
            && art.language_tag == pins.lang
            && art.layout_direction.as_deref() == pins.dir.map(Direction::as_str)
    })
}

/// The `ETag` of a layout response: the layout's hash salted with the build,
/// live runtime/bridge hashes this server runs, and negotiated locale, quoted
/// as the header requires. A client that cached the payload from an earlier
/// build, bundle, or locale therefore never revalidates to a 304: the markup
/// and script it holds came from a different render context, and only a fresh
/// 200 replaces them.
pub(super) fn layout_etag_salt(state: &ServerState, is_spa: bool, locale: &str) -> String {
    let mut salt = aether_web_ssr::aether_build_version::WORKSPACE_BUILD_ID.to_string();
    if let Ok(guard) = state.runtime_cache.read() {
        if let Some(ref entry) = *guard {
            if !entry.hash.is_empty() {
                salt.push('-');
                salt.push_str(&entry.hash);
            }
        }
    }
    if state.mode == "development" {
        if let Some(bh) = crate::jit::web::get_host_bridge_hash() {
            salt.push('-');
            salt.push_str(&bh);
        }
    }
    if is_spa {
        salt.push_str("-spa");
    }
    if !locale.is_empty() {
        salt.push('-');
        salt.push_str(locale);
    }
    salt
}

pub(super) fn layout_etag(lfh: &str, salt: &str) -> String {
    format!("\"{}-{}\"", lfh, salt)
}

/// Whether an `If-None-Match` entry names `etag_quoted`. The comparison is
/// opaque and exact (bare or quoted, weak validators accepted): a tag from
/// another build, or a bare layout hash, does not match.
pub(super) fn if_none_match_hits(headers: &HeaderMap, etag_quoted: &str) -> bool {
    let bare = etag_quoted.trim_matches('"');
    !bare.is_empty()
        && headers
            .get_all(IF_NONE_MATCH)
            .iter()
            .filter_map(|h| h.to_str().ok())
            .flat_map(|v| v.split(','))
            .map(|t| t.trim().trim_start_matches("W/").trim_matches('"'))
            .any(|t| t == bare)
}

/// `X-Aether-Trust: 1|0`: the route's trust decision, on every layout
/// response including 304s. The runtime takes trust from this header and
/// from nowhere else -- never from a body it fetched.
pub(super) fn insert_trust_header(headers: &mut HeaderMap, is_route_trusted: bool) {
    headers.insert(
        HEADER_NAME_X_AETHER_TRUST.clone(),
        HeaderValue::from_static(if is_route_trusted { "1" } else { "0" }),
    );
}

/// `Link: <route script>; rel=modulepreload` on a page that was fetched
/// rather than navigated to (the SPA sends `Sec-Fetch-Dest: empty`), so the
/// client starts importing the route's code as soon as the headers arrive. A
/// navigation runs the page's inline copy, where a preload would only fetch
/// the same code twice. The header depends on the request's destination,
/// hence `Vary`.
pub(super) fn insert_route_script_link(
    headers: &mut HeaderMap,
    request_headers: &HeaderMap,
    artifacts: &aether_web_ssr::CanonicalLayoutArtifacts,
) {
    headers.append(axum::http::header::VARY, HeaderValue::from_static("Sec-Fetch-Dest"));
    let dest = request_headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()).unwrap_or("");
    if matches!(dest, "document" | "iframe" | "frame") {
        return;
    }
    if let Some(path) = artifacts.route_scripts.page_path(&artifacts.route) {
        let link =
            format!("<{}{}>; rel=modulepreload", aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX, path);
        if let Ok(v) = HeaderValue::from_str(&link) {
            headers.insert(axum::http::header::LINK, v);
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02X}", b)).collect()
}

/// Gives a protobuf layout response its route state as a typed
/// `state_delta`: native clients read `initial_entities`, `state_delta` and
/// the screen's `initial_state`, never the JSON `dynamic_state`.
/// `state_json` is the merged state the web page is rendered with (initial
/// state, route mock data, experiment flags); keys the screen already carries
/// with an equal value, and non-state keys (`diagnostics`, `sys`), are left
/// out (`aether_literal_json::layout_state_delta`). `dynamic_state` itself is
/// not changed.
pub(crate) fn attach_native_state_delta(
    resp: &mut layout_rust_proto::LayoutResponse,
    state_json: &[u8],
) {
    attach_native_state_delta_with_screen(resp, state_json, None);
}

pub(crate) fn attach_native_state_delta_with_screen(
    resp: &mut layout_rust_proto::LayoutResponse,
    state_json: &[u8],
    fallback_visual_tree: Option<&[u8]>,
) {
    let vt = if !resp.visual_tree().is_empty() {
        resp.visual_tree()
    } else {
        fallback_visual_tree.unwrap_or(&[])
    };
    match aether_literal_json::layout_state_delta(state_json, vt) {
        Ok(delta) => {
            aether_literal_json::merge_into_state_delta(resp, delta);
        }
        Err(e) => {
            aether_log!("⚠️  [Http Gateway] Route state not sent as a state_delta: {}", e);
        }
    }
}

#[derive(Deserialize, Default, Clone)]
pub struct LayoutQuery {
    #[serde(default)]
    pub route: String,
    pub lfh: Option<String>,
    #[serde(alias = "clientVersion")]
    pub client_version: Option<String>,
    /// `pb` for the route's protobuf (native clients); `spa` for SPA route
    /// fetches (external route script); anything else, or nothing, is its full
    /// HTML page. See [`wants_protobuf`] and [`wants_spa`].
    pub format: Option<String>,
    #[serde(alias = "force_recompile", alias = "forceRecompile")]
    pub force_recompile: Option<String>,
    pub theme: Option<String>,
    pub platform: Option<String>,
    #[serde(alias = "aether_os")]
    pub os: Option<String>,
    pub scale: Option<String>,
    pub lang: Option<String>,
    #[serde(alias = "client_type", alias = "clientType")]
    pub client: Option<String>,
    #[serde(alias = "mode")]
    pub framework: Option<String>,
    #[serde(alias = "serving_mode", alias = "servingMode")]
    pub serving_mode: Option<String>,
    pub profile: Option<String>,
    #[serde(alias = "is_embedded", alias = "isEmbedded")]
    pub embedded: Option<String>,
    /// `nojs=1` (or `__ae_nojs=1`) asks for every repeater row in the HTML, as
    /// a crawler gets; see [`aether_web_ssr::is_crawler_or_no_js_request`].
    #[serde(alias = "__ae_nojs")]
    pub nojs: Option<String>,
}

/// Whether a layout request asks for the route's protobuf (native clients)
/// rather than its HTML page: the only two forms a route is served in.
/// `format=pb`, a `.pb` path or a protobuf `Accept` select protobuf; every
/// other request -- `Accept: application/json` included -- gets the page.
pub fn wants_protobuf(format: Option<&str>, raw_path: &str, headers: &HeaderMap) -> bool {
    if format == Some("pb") || raw_path.ends_with(".pb") {
        return true;
    }
    let accept = headers.get(ACCEPT).and_then(|h| h.to_str().ok()).unwrap_or("");
    accept.contains("application/octet-stream")
        || accept.contains("application/x-protobuf")
        || accept.contains("application/protobuf")
}

/// Whether a layout request asks for the route's raw Markdown source
/// (`format=md`, `format=markdown`, or `Accept: text/markdown`).
pub fn wants_markdown(format: Option<&str>, headers: &HeaderMap) -> bool {
    if matches!(format, Some("md" | "markdown")) {
        return true;
    }
    let accept = headers.get(ACCEPT).and_then(|h| h.to_str().ok()).unwrap_or("");
    accept.contains("text/markdown")
}

/// Whether a layout request is an SPA fetch (`format=spa` or `Sec-Fetch-Dest: empty`),
/// which references the route script externally via `src` and omits inlined global
/// bundles and dev-only bridge scripts.
pub fn wants_spa(format: Option<&str>, headers: &HeaderMap) -> bool {
    if format == Some("page") {
        return false;
    }
    if format == Some("spa") {
        return true;
    }
    headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) == Some("empty")
}

pub(crate) fn resolve_os(headers: &HeaderMap, query_os: Option<&str>) -> Option<&'static str> {
    if let Some(q) = query_os {
        let trimmed = q.trim();
        if !trimmed.eq_ignore_ascii_case("auto") && !trimmed.eq_ignore_ascii_case("system") {
            if let Some(os) = aether_web_ssr::web::normalize_os(trimmed) {
                return Some(os);
            }
        }
    }
    aether_web_ssr::web::detect_os_from_headers(
        headers.get("sec-ch-ua-platform").and_then(|h| h.to_str().ok()),
        headers.get(USER_AGENT).and_then(|h| h.to_str().ok()),
    )
}

pub(super) fn inject_system_env_into_json(
    val: &mut serde_json::Value,
    theme: Option<&str>,
    scale: Option<&str>,
    platform: Option<&str>,
    os: Option<&str>,
    locale: Option<&str>,
    dir: Option<&str>,
) {
    if let Some(obj) = val.as_object_mut() {
        let mut sys_map = obj.get("sys").and_then(|v| v.as_object()).cloned().unwrap_or_default();

        if let Some(t) = theme {
            let resolved = if t == "system" { "light" } else { t };
            sys_map.insert("theme".to_string(), serde_json::Value::String(resolved.to_string()));
        }
        if let Some(s) = scale {
            sys_map.insert("scale".to_string(), serde_json::Value::String(s.to_string()));
            sys_map.insert("font_scale".to_string(), serde_json::Value::String(s.to_string()));
        }
        let resolved_plat = match platform {
            Some("mweb" | "dweb") | None => "web",
            Some(p) => p,
        };
        sys_map
            .insert("platform".to_string(), serde_json::Value::String(resolved_plat.to_string()));
        if let Some(o) = os {
            sys_map.insert("os".to_string(), serde_json::Value::String(o.to_string()));
        }
        if let Some(l) = locale {
            sys_map.insert("locale".to_string(), serde_json::Value::String(l.to_string()));
        }
        if let Some(d) = dir {
            sys_map.insert("dir".to_string(), serde_json::Value::String(d.to_string()));
        }

        obj.insert("sys".to_string(), serde_json::Value::Object(sys_map));
    }
}

pub(crate) fn parse_locale_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    for cookie_hdr in headers.get_all(COOKIE).iter().filter_map(|h| h.to_str().ok()) {
        for cookie_pair in cookie_hdr.split(';') {
            let pair = cookie_pair.trim();
            if let Some(val) = pair.strip_prefix("ae_locale=") {
                let decoded = crate::handlers::url_decode(val);
                let trimmed = decoded.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn insert_locale_vary_header(
    headers: &mut HeaderMap,
    app_cfg: &crate::config::AppConfig,
) {
    if app_cfg.i18n.supported_locales.len() > 1 {
        headers
            .append(axum::http::header::VARY, HeaderValue::from_static("Accept-Language, Cookie"));
    }
}

/// A layout response depends on the layouts the client says it holds (`X-Aether-LFH` /
/// `X-Aether-LFHs`): a 304, or a response that omits the layout, is right for that client only.
pub(crate) fn insert_lfh_vary_header(headers: &mut HeaderMap) {
    headers
        .append(axum::http::header::VARY, HeaderValue::from_static("X-Aether-LFH, X-Aether-LFHs"));
}

/// Negotiates the request's app locale (`sys.locale`) from `?lang=`, the
/// `ae_locale` cookie and `Accept-Language` (see [`crate::negotiate::negotiate`]).
pub(crate) fn negotiate_request_locale(
    headers: &HeaderMap,
    query_lang: Option<&str>,
    i18n: &crate::config::AppI18nConfig,
) -> String {
    let cookie_locale = parse_locale_cookie(headers);
    let accept_language =
        headers.get(axum::http::header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok());
    crate::negotiate::negotiate(i18n, query_lang, cookie_locale.as_deref(), accept_language)
}

/// A screen's pinned language (`UIScreen.language_tag`, canonical) and root
/// direction (`UIScreen.layout_direction`; `AUTO` and unspecified pin
/// nothing), read the same way the SSR transcoder reads them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ScreenPins {
    pub lang: Option<String>,
    pub dir: Option<Direction>,
}

impl ScreenPins {
    pub(crate) fn from_screen(screen: &layout_rust_proto::UIScreen) -> Self {
        Self::from_screen_view(screen.as_view())
    }

    pub(crate) fn from_screen_view(screen: layout_rust_proto::UIScreenView<'_>) -> Self {
        Self {
            lang: aether_common::locale_direction::canonicalize_tag(
                screen.language_tag().to_str().unwrap_or(""),
            ),
            dir: match screen.layout_direction() {
                layout_rust_proto::LayoutDirection::Ltr => Some(Direction::Ltr),
                layout_rust_proto::LayoutDirection::Rtl => Some(Direction::Rtl),
                _ => None,
            },
        }
    }

    pub(crate) fn from_visual_tree(visual_tree_bytes: &[u8]) -> Self {
        if visual_tree_bytes.is_empty() {
            return Self::default();
        }
        aether_web_ssr::with_zero_copy_screen_view(visual_tree_bytes, |screen| {
            Ok(Self::from_screen_view(screen))
        })
        .unwrap_or_default()
    }
}

/// Stamps a protobuf layout response with the negotiated app locale and the
/// screen's resolved root direction (`LayoutResponse.locale` and
/// `layout_direction`), which native clients read into `sys.locale` and
/// `sys.dir`. Returns the root direction.
pub(crate) fn stamp_locale_and_direction(
    resp: &mut layout_rust_proto::LayoutResponse,
    i18n: &crate::config::AppI18nConfig,
    app_locale: &str,
    pins: &ScreenPins,
) -> Direction {
    let (_, root_dir) = crate::negotiate::resolve_screen_locale_and_dir(
        i18n,
        app_locale,
        pins.lang.as_deref(),
        pins.dir,
    );
    resp.set_locale(app_locale.to_string());
    resp.set_layout_direction(match root_dir {
        Direction::Ltr => layout_rust_proto::LayoutDirection::Ltr,
        Direction::Rtl => layout_rust_proto::LayoutDirection::Rtl,
    });
    root_dir
}

/// Stamps the resolved locale into `base_lfh` when serving a non-default locale
/// so client layout caches (both web and native) never alias layouts across locales.
pub(crate) fn localize_lfh(
    base_lfh: &str,
    app_locale: &str,
    i18n: &crate::config::AppI18nConfig,
) -> String {
    if base_lfh.is_empty() || app_locale.is_empty() || app_locale == i18n.default_locale {
        return base_lfh.to_string();
    }
    let suffix = format!("_{app_locale}");
    if base_lfh.ends_with(&suffix) {
        base_lfh.to_string()
    } else {
        format!("{base_lfh}{suffix}")
    }
}

/// Translates a client-supplied LFH header/query parameter for `app_locale` back
/// to the base (default-locale) LFH stored in `SCREEN_CACHE` so `resolve_layout_three_tier`
/// only deduplicates when the client holds the layout for the *same* locale.
pub(crate) fn unlocalize_client_lfh(
    client_cached_lfh: Option<&str>,
    app_locale: &str,
    i18n: &crate::config::AppI18nConfig,
) -> Option<String> {
    let raw = client_cached_lfh?;
    let mut out_tokens = Vec::new();
    let target_suffix = format!("_{app_locale}");
    for tok in raw.split(',') {
        let trimmed = tok.trim();
        if trimmed.is_empty() {
            continue;
        }
        if app_locale == i18n.default_locale {
            let has_non_default_locale_suffix = i18n
                .supported_locales
                .iter()
                .filter(|loc| loc.as_str() != i18n.default_locale)
                .any(|loc| trimmed.ends_with(&format!("_{loc}")))
                || trimmed.ends_with("_en-XA")
                || trimmed.ends_with("_ar-XB");
            if !has_non_default_locale_suffix {
                out_tokens.push(trimmed.to_string());
            }
        } else if let Some(base) = trimmed.strip_suffix(&target_suffix) {
            if !base.is_empty() {
                out_tokens.push(base.to_string());
            }
        }
    }
    if out_tokens.is_empty() {
        None
    } else {
        Some(out_tokens.join(","))
    }
}

/// Resolves every key in `screen.messages` against `catalog` for `app_locale`
/// (falling back per key through CLDR parent tags to `default_locale`, or keeping
/// the compiled default message AST). Returns `(screen_changed, messages_changed)`.
pub(crate) fn localize_screen_messages(
    screen: &mut layout_rust_proto::UIScreen,
    app_locale: &str,
    i18n: &crate::config::AppI18nConfig,
    catalog: &aether_i18n_catalog::CatalogBundle,
) -> (bool, bool) {
    let mut screen_changed = false;
    let mut messages_changed = false;

    if app_locale != i18n.default_locale {
        let root_lfh = screen.root().lfh().to_string();
        if !root_lfh.is_empty() {
            let localized_root_lfh = localize_lfh(&root_lfh, app_locale, i18n);
            if localized_root_lfh != root_lfh {
                screen.root_mut().set_lfh(localized_root_lfh);
                screen_changed = true;
            }
        }
    }

    let default_messages = aether_literal_json::screen_messages_to_map(&screen.as_view());
    if !default_messages.is_empty() {
        let resolved = catalog.resolve_screen_messages(app_locale, &default_messages);
        if resolved != default_messages {
            aether_literal_json::set_screen_messages(screen, &resolved);
            screen_changed = true;
            messages_changed = true;
        }
    }

    (screen_changed, messages_changed)
}

pub(crate) fn localize_visual_tree_bytes(
    vt_bytes: &[u8],
    app_locale: &str,
    i18n: &crate::config::AppI18nConfig,
    catalog: &aether_i18n_catalog::CatalogBundle,
) -> (Option<Vec<u8>>, bool) {
    if vt_bytes.is_empty() {
        return (None, false);
    }
    if app_locale == i18n.default_locale {
        let has_messages = aether_web_ssr::with_zero_copy_screen_view(vt_bytes, |screen| {
            Ok(!screen.messages().is_empty())
        })
        .unwrap_or(true);
        if !has_messages {
            return (None, false);
        }
    }
    let Ok(mut screen) = aether_web_ssr::parse_upb_screen_from_bytes(vt_bytes) else {
        return (None, false);
    };
    let (screen_changed, messages_changed) =
        localize_screen_messages(&mut screen, app_locale, i18n, catalog);
    if screen_changed {
        let serialized = screen.serialize().ok().map(|b| b.to_vec());
        (serialized, messages_changed)
    } else {
        (None, false)
    }
}

pub(super) static ACCESS_CONTROL_EXPOSE_HDR: HeaderValue = HeaderValue::from_static(
    "Server-Timing, Cache-Status, ETag, Content-Length, X-Aether-Route, X-Aether-Trust, X-Aether-Token",
);
pub(super) static HEADER_NAME_SERVER_TIMING: HeaderName = HeaderName::from_static("server-timing");
pub(super) static HEADER_NAME_CACHE_STATUS: HeaderName = HeaderName::from_static("cache-status");
pub(super) static HEADER_NAME_X_AETHER_ROUTE: HeaderName =
    HeaderName::from_static("x-aether-route");
static HEADER_NAME_X_AETHER_TRUST: HeaderName = HeaderName::from_static("x-aether-trust");

pub(super) fn get_cache_tier_name(tier: u8, sub_tier: Option<&str>) -> &'static str {
    match tier {
        1 => {
            if let Some(s) = sub_tier {
                if s.contains("Disk") {
                    "Server Disk"
                } else if s.contains("JIT") || s.contains("Recompile") {
                    "JIT Compiler"
                } else {
                    "Server Memory"
                }
            } else {
                "Server Memory"
            }
        }
        2 => "Server Disk",
        3 => "JIT Compiler",
        _ => "Static CDN",
    }
}

pub(super) fn get_source_root(state: &ServerState) -> PathBuf {
    state.project_root.join(&state.config.routing.src_dir)
}

pub(super) fn parse_asset_cache_cookie(
    headers: &axum::http::HeaderMap,
) -> (Option<String>, Option<String>, Option<String>) {
    let mut bundle_id = None;
    let mut js_hash = None;
    let mut css_hash = None;
    if let Some(cookie_str) = headers.get("cookie").and_then(|h| h.to_str().ok()) {
        for cookie_pair in cookie_str.split(';') {
            let pair = cookie_pair.trim();
            let prefix_opt = if pair.starts_with("ae_cache=") {
                Some("ae_cache=".len())
            } else if pair.starts_with("aether_cached=") {
                Some("aether_cached=".len())
            } else {
                None
            };
            if let Some(prefix_len) = prefix_opt {
                let val = &pair[prefix_len..];
                let decoded = crate::handlers::url_decode(val);
                for token in decoded.split('|') {
                    if token.starts_with("b:") {
                        bundle_id = Some(token["b:".len()..].to_string());
                    } else if token.starts_with("bundle:") {
                        bundle_id = Some(token["bundle:".len()..].to_string());
                    } else if token.starts_with("js:") {
                        js_hash = Some(token["js:".len()..].to_string());
                    } else if token.starts_with("css:") {
                        css_hash = Some(token["css:".len()..].to_string());
                    }
                }
            }
        }
    }
    (bundle_id, js_hash, css_hash)
}

pub(super) fn parse_compiler_profile_str(s: &str) -> Option<aether_web_ssr::CompilerProfile> {
    match s.trim().to_lowercase().as_str() {
        "permissive" => Some(aether_web_ssr::CompilerProfile::Permissive),
        "parity" => Some(aether_web_ssr::CompilerProfile::Parity),
        "strict" => Some(aether_web_ssr::CompilerProfile::Strict),
        _ => None,
    }
}

pub(super) fn parse_compiler_profile_cookie(
    headers: &axum::http::HeaderMap,
) -> Option<aether_web_ssr::CompilerProfile> {
    if let Some(cookie_str) = headers.get(COOKIE).and_then(|h| h.to_str().ok()) {
        for cookie_pair in cookie_str.split(';') {
            let pair = cookie_pair.trim();
            if let Some(val) = pair
                .strip_prefix("ae_compiler_profile=")
                .or_else(|| pair.strip_prefix("aether_compiler_profile="))
            {
                if let Some(p) = parse_compiler_profile_str(val) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Whether `err_route` (e.g. `"/login"` or `"401"`) can be resolved from
/// `SCREEN_CACHE`, compiled `dist/`, or `src/`.
pub(super) fn is_error_route_resolvable(state: &ServerState, err_route: &str) -> bool {
    let clean = err_route.trim_start_matches('/');
    if clean.is_empty() {
        return false;
    }
    let in_cache = crate::jit::SCREEN_CACHE
        .read()
        .ok()
        .and_then(|guard| {
            guard
                .as_ref()
                .map(|map| map.contains_key(clean) || map.contains_key(&format!("/{clean}")))
        })
        .unwrap_or(false);
    if in_cache {
        return true;
    }
    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    if dist_root.join(format!("{clean}.pb")).is_file()
        || dist_root.join(format!("{clean}.html")).is_file()
    {
        return true;
    }
    let src_root = get_source_root(state);
    crate::handlers::resolve_route_to_source_file(&src_root, clean).is_some()
}
