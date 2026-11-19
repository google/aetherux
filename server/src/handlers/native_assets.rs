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

//! Native asset delivery: the precompiled `StyleTable` and the platform
//! `DesignTokens` a mobile client renders with.
//!
//! A native `LayoutResponse` never carries CSS. It always names the server's
//! current asset hashes (`styles_hash`, `tokens_hash`) and attaches the bytes
//! (`style_table`, `tokens`) only when the hash the client reported in
//! `X-Aether-Styles-Hash` / `X-Aether-Tokens-Hash` differs. The bytes are the
//! files the bundler and the JIT write to `dist/`, the same files the app's
//! install-time seed is built from, and every hash is the one the asset
//! embeds (`StyleTable.styles_hash`, `DesignTokens.token_hash`), so the seed,
//! the server and the client's persisted copies agree by construction.
//!
//! A screen's style ids index the app table, named by
//! `UIScreen.style_table_hash`, plus the screen's own route table
//! (`UIScreen.route_styles`) for styles the app table lacks. Bundled screens
//! come linked that way. A screen the server compiled itself (JIT) is
//! unlinked; it is linked here against the app's rules, as a route table over
//! the served app table, so the response keeps naming the app table and the
//! client keeps its cached copy.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use aether_common::native_assets::{
    icons_bundle_file_name, style_table_file_name, tokens_file_name, ICONS_DIR, ICONS_HASH_HEADER,
    LATEST, PLATFORM_HEADER, PROTOCOL_EPOCH_HEADER, STYLES_DIR, STYLES_HASH_HEADER,
    STYLE_RULES_FILE, TOKENS_HASH_HEADER,
};
use aether_common::PROTOCOL_EPOCH;
use aether_web_ssr::ProtoParse as _;
use layout_rust_proto::{DesignTokens, IconBundle, LayoutResponse, StyleSheet, StyleTable};

use crate::state::ServerState;

/// What a native client reported about the assets it holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NativeAssetRequest {
    /// `android` / `ios` / `flutter`, or `None` when it could not be determined.
    pub platform: Option<String>,
    pub styles_hash: Option<String>,
    pub tokens_hash: Option<String>,
    pub icons_hash: Option<String>,
    /// The wire protocol epoch the client reported, `None` when it sent none.
    pub protocol_epoch: Option<u32>,
}

impl NativeAssetRequest {
    /// Reads the native asset headers; `platform_hint` (from the user agent
    /// or query) is used when the client did not send `X-Aether-Platform`.
    pub fn from_headers(headers: &axum::http::HeaderMap, platform_hint: Option<&str>) -> Self {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|h| h.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let platform = header(PLATFORM_HEADER)
            .map(|p| p.to_ascii_lowercase())
            .or_else(|| platform_hint.map(str::to_ascii_lowercase))
            .filter(|p| p == "android" || p == "ios" || p == "macos" || p == "flutter");
        Self {
            platform,
            styles_hash: header(STYLES_HASH_HEADER),
            tokens_hash: header(TOKENS_HASH_HEADER),
            icons_hash: header(ICONS_HASH_HEADER),
            protocol_epoch: header(PROTOCOL_EPOCH_HEADER).map(|e| e.parse().unwrap_or(u32::MAX)),
        }
    }

    /// Whether the client reported a wire protocol epoch other than this
    /// server's ([`PROTOCOL_EPOCH`]): it would misread the response, so the
    /// server answers 426 Upgrade Required instead. A client that reports none
    /// predates the header and is served.
    pub fn epoch_mismatch(&self) -> bool {
        self.protocol_epoch.is_some_and(|e| e != PROTOCOL_EPOCH)
    }
}

/// The answer to a native client that reported another wire protocol epoch
/// ([`NativeAssetRequest::epoch_mismatch`]): 426 Upgrade Required, naming the
/// server's epoch.
pub fn epoch_mismatch_response(request: &NativeAssetRequest) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    crate::aether_log!(
        "⚠️ Native client speaks protocol epoch {:?}, this server {PROTOCOL_EPOCH}: 426",
        request.protocol_epoch
    );
    (
        axum::http::StatusCode::UPGRADE_REQUIRED,
        [(PROTOCOL_EPOCH_HEADER, PROTOCOL_EPOCH.to_string())],
        format!("This server speaks Aether protocol epoch {PROTOCOL_EPOCH}; update the app."),
    )
        .into_response()
}

/// One served asset: its embedded hash and bytes.
#[derive(Debug, Clone)]
pub struct NativeAsset {
    pub hash: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone)]
struct CachedFile {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    asset: NativeAsset,
}

/// Keyed by path; re-read only when the file's mtime or length changes, so a
/// rebuild (or the JIT rewriting the stylesheet) is picked up on the next
/// request without hashing on every one.
static FILE_CACHE: LazyLock<Mutex<Vec<CachedFile>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Which asset a file holds, so its embedded hash can be read.
#[derive(Debug, Clone, Copy)]
enum AssetKind {
    StyleTable,
    Tokens,
    IconBundle,
}

/// The hash `bytes` embeds; `None` if they don't parse or name no hash.
fn embedded_hash(kind: AssetKind, bytes: &[u8]) -> Option<String> {
    let hash = match kind {
        AssetKind::StyleTable => StyleTable::parse(bytes).ok()?.styles_hash().to_string(),
        AssetKind::Tokens => DesignTokens::parse(bytes).ok()?.token_hash().to_string(),
        AssetKind::IconBundle => IconBundle::parse(bytes).ok()?.bundle_hash().to_string(),
    };
    (!hash.is_empty()).then_some(hash)
}

fn load_asset(path: &Path, kind: AssetKind) -> Option<NativeAsset> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok();
    let len = meta.len();
    if let Ok(cache) = FILE_CACHE.lock() {
        if let Some(hit) =
            cache.iter().find(|c| c.path == path && c.modified == modified && c.len == len)
        {
            return Some(hit.asset.clone());
        }
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let Some(hash) = embedded_hash(kind, &bytes) else {
        crate::aether_log!("⚠️ {} names no hash; rebuild with the current bundler", path.display());
        return None;
    };
    let asset = NativeAsset { hash, bytes: Arc::from(bytes) };
    if let Ok(mut cache) = FILE_CACHE.lock() {
        cache.retain(|c| c.path != path);
        cache.push(CachedFile { path: path.to_path_buf(), modified, len, asset: asset.clone() });
    }
    Some(asset)
}

/// `dist/<styles dir>/styles.latest.pb`.
pub fn style_table_path(dist_root: &Path) -> PathBuf {
    dist_root.join(crate::jit::web::get_styles_dir_name()).join(style_table_file_name(LATEST))
}

/// `dist/_aether/styles/tokens.<platform>.latest.pb`.
pub fn tokens_path(dist_root: &Path, platform: &str) -> PathBuf {
    dist_root.join(STYLES_DIR).join(tokens_file_name(platform, LATEST))
}

/// `dist/_aether/icons/icons.latest.pb`.
pub fn icons_bundle_path(dist_root: &Path) -> PathBuf {
    dist_root.join(ICONS_DIR).join(icons_bundle_file_name(LATEST))
}

/// The assets the server currently serves to a native `platform` client.
pub fn current_assets(
    dist_root: &Path,
    platform: Option<&str>,
) -> (Option<NativeAsset>, Option<NativeAsset>) {
    let style_table = load_asset(&style_table_path(dist_root), AssetKind::StyleTable);
    let tokens = platform.and_then(|p| {
        load_asset(&tokens_path(dist_root, p), AssetKind::Tokens).or_else(|| {
            (p == "macos")
                .then(|| load_asset(&tokens_path(dist_root, "ios"), AssetKind::Tokens))
                .flatten()
        })
    });
    (style_table, tokens)
}

/// The active `IconBundle` (`dist/_aether/icons/icons.latest.pb`), if built.
pub fn current_icon_bundle(dist_root: &Path) -> Option<NativeAsset> {
    load_asset(&icons_bundle_path(dist_root), AssetKind::IconBundle)
}

/// Whether the client's copy of any native asset is stale, i.e. whether a 304
/// would leave it rendering with outdated styles, tokens, or icons.
pub fn client_assets_stale(state: &ServerState, request: &NativeAssetRequest) -> bool {
    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    let (style_table, tokens) = current_assets(&dist_root, request.platform.as_deref());
    let icon_bundle = current_icon_bundle(&dist_root);
    let stale = |asset: &Option<NativeAsset>, reported: &Option<String>| {
        asset.as_ref().is_some_and(|a| reported.as_deref() != Some(a.hash.as_str()))
    };
    request.epoch_mismatch()
        || stale(&style_table, &request.styles_hash)
        || stale(&tokens, &request.tokens_hash)
        || stale(&icon_bundle, &request.icons_hash)
}

/// Shapes `resp` for a native client: no CSS, the current hashes always, and
/// each asset's bytes only when the client's reported hash differs.
pub fn finalize_native_response(
    resp: &mut LayoutResponse,
    request: &NativeAssetRequest,
    dist_root: &Path,
) {
    let (style_table, tokens) = current_assets(dist_root, request.platform.as_deref());
    let icon_bundle = current_icon_bundle(dist_root);
    if !resp.visual_tree().is_empty() {
        link_unlinked_screen(resp, style_table.as_ref(), dist_root);
        if !screen_is_linked(resp.visual_tree()) {
            // Native cores drop inline styles, so this screen would render unstyled.
            crate::aether_log!(
                "⚠️ [styles] native response is unlinked (no {}): it will render unstyled",
                style_rules_path(dist_root).display()
            );
        }
        // Native clients read styles from the table only; web SSR keeps the full screen.
        let stripped = aether_styles::native_wire_bytes(resp.visual_tree());
        resp.set_visual_tree(stripped);
    }
    link_and_strip_tree_patches(resp, style_table.as_ref(), dist_root);
    apply_assets_with_icons(
        resp,
        request,
        style_table.as_ref(),
        tokens.as_ref(),
        icon_bundle.as_ref(),
    );
}

/// Links any unlinked `InsertNode.node` / `UpdateNode.node` subtrees in `resp.tree_patches`
/// against `app_table` (writing any new sets into `resp.route_styles`) and strips inline style
/// fields from linked patch nodes for native clients.
fn link_and_strip_tree_patches(
    resp: &mut LayoutResponse,
    app_table: Option<&NativeAsset>,
    dist_root: &Path,
) {
    if !resp.has_tree_patches() || resp.tree_patches().patches().is_empty() {
        return;
    }
    fn has_style_id(node: layout_rust_proto::UINodeView<'_>) -> bool {
        node.style() != 0
            || node.has_style_switch()
            || node.styled_runs().iter().any(|r| r.style() != 0)
            || node.children().iter().any(has_style_id)
    }
    fn needs_linking(node: layout_rust_proto::UINodeView<'_>) -> bool {
        !has_style_id(node)
            && (node.has_layout_style()
                || node.has_hover_style()
                || node.has_active_style()
                || !node.class_selectors().is_empty()
                || node.styled_runs().iter().any(|r| !r.class_selectors().is_empty())
                || node.children().iter().any(needs_linking))
    }
    fn strip_linked_node(node: layout_rust_proto::UINodeView<'_>) -> layout_rust_proto::UINode {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_style_table_hash("linked");
        screen.set_root(node.to_owned());
        aether_styles::strip_for_native(&mut screen);
        screen.root().to_owned()
    }

    let any_needs_linking = resp.tree_patches().patches().iter().any(|p| {
        (p.has_insert() && p.insert().has_node() && needs_linking(p.insert().node()))
            || (p.has_update() && p.update().has_node() && needs_linking(p.update().node()))
    });

    if any_needs_linking {
        if let Some(rules) = std::fs::read(style_rules_path(dist_root))
            .ok()
            .and_then(|bytes| StyleSheet::parse(&bytes).ok())
        {
            let mut index = aether_styles::RuleIndex::new();
            index.add_sheet(rules.as_view(), "app");
            let app = app_table.and_then(|t| StyleTable::parse(&t.bytes).ok());
            let mut builder = match &app {
                Some(app) => aether_styles::TableBuilder::extending(app),
                None => aether_styles::TableBuilder::new(),
            };
            let len = resp.tree_patches().patches().len();
            for i in 0..len {
                let mut patches = resp.tree_patches_mut();
                let mut patch_list = patches.patches_mut();
                let Some(mut patch) = patch_list.get_mut(i) else {
                    continue;
                };
                if patch.has_insert()
                    && patch.insert().has_node()
                    && needs_linking(patch.insert().node())
                {
                    let findings = aether_styles::link_tree(
                        patch.insert_mut().node_mut(),
                        &index,
                        &aether_styles::LinkOptions::CSS,
                        &mut builder,
                    );
                    for f in findings {
                        crate::aether_log!("⚠️ [styles] {} {}: {}", f.code, f.node_id, f.message);
                    }
                } else if patch.has_update()
                    && patch.update().has_node()
                    && needs_linking(patch.update().node())
                {
                    let findings = aether_styles::link_tree(
                        patch.update_mut().node_mut(),
                        &index,
                        &aether_styles::LinkOptions::CSS,
                        &mut builder,
                    );
                    for f in findings {
                        crate::aether_log!("⚠️ [styles] {} {}: {}", f.code, f.node_id, f.message);
                    }
                }
            }
            if builder.has_new_entries() {
                resp.set_route_styles(builder.finish());
            }
        }
    }

    let len = resp.tree_patches().patches().len();
    for i in 0..len {
        let mut patches = resp.tree_patches_mut();
        let mut patch_list = patches.patches_mut();
        let Some(mut patch) = patch_list.get_mut(i) else {
            continue;
        };
        if patch.has_insert() && patch.insert().has_node() && has_style_id(patch.insert().node()) {
            let stripped = strip_linked_node(patch.insert().node());
            patch.insert_mut().set_node(stripped);
        } else if patch.has_update()
            && patch.update().has_node()
            && has_style_id(patch.update().node())
        {
            let stripped = strip_linked_node(patch.update().node());
            patch.update_mut().set_node(stripped);
        }
    }
}

/// `dist/<styles dir>/style_rules.latest.pb`: the app's `StyleSheet`.
pub fn style_rules_path(dist_root: &Path) -> PathBuf {
    dist_root.join(crate::jit::web::get_styles_dir_name()).join(STYLE_RULES_FILE)
}

/// Links `resp`'s screen when it does not index `app_table` (a JIT compile):
/// styles the app table holds keep its ids, and the rest go into a route table
/// over it, carried in the screen (`UIScreen.route_styles`), which the client
/// appends to its app table. The response keeps naming the app table. Returns
/// whether the screen was linked; `false` when it already indexes `app_table`,
/// or there is nothing to link with.
fn link_unlinked_screen(
    resp: &mut LayoutResponse,
    app_table: Option<&NativeAsset>,
    dist_root: &Path,
) -> bool {
    let Some(mut screen) = aether_styles::ScreenBytes::parse(resp.visual_tree()) else {
        return false;
    };
    let linked_hash = screen.screen.style_table_hash().to_str().unwrap_or_default().to_string();
    if !linked_hash.is_empty() && app_table.is_some_and(|t| t.hash == linked_hash) {
        return false;
    }
    let Some(rules) = std::fs::read(style_rules_path(dist_root))
        .ok()
        .and_then(|bytes| StyleSheet::parse(&bytes).ok())
    else {
        return false;
    };
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(rules.as_view(), "app");
    let app = app_table.and_then(|t| StyleTable::parse(&t.bytes).ok());
    let mut builder = match &app {
        Some(app) => aether_styles::TableBuilder::extending(app),
        None => aether_styles::TableBuilder::new(),
    };
    for finding in screen.link(&index, &mut builder) {
        crate::aether_log!("⚠️ [styles] {} {}: {}", finding.code, finding.node_id, finding.message);
    }
    let has_route_styles = builder.has_new_entries();
    let route = builder.finish();
    // Without an app table, the route table (bases 0) holds every style and
    // names the screen.
    let app_hash = match &app {
        Some(app) => app.styles_hash().to_string(),
        None => route.styles_hash().to_string(),
    };
    resp.set_visual_tree(screen.finish_route(&app_hash, has_route_styles.then_some(route)));
    true
}

/// Whether the serialized `UIScreen` `visual_tree` is what a native core can style: linked (it
/// names a style table), or carrying no inline styles at all. An empty or unparsable tree has
/// nothing to style and counts as linked.
pub fn screen_is_linked(visual_tree: &[u8]) -> bool {
    fn has_inline_styles(node: layout_rust_proto::UINodeView<'_>) -> bool {
        node.has_layout_style()
            || node.has_hover_style()
            || node.has_active_style()
            || node.children().iter().any(has_inline_styles)
    }
    let Ok(screen) = layout_rust_proto::UIScreen::parse(visual_tree) else {
        return true;
    };
    !screen.style_table_hash().is_empty() || !has_inline_styles(screen.root())
}

/// [`finalize_native_response`] against already-loaded assets.
pub fn apply_assets(
    resp: &mut LayoutResponse,
    request: &NativeAssetRequest,
    style_table: Option<&NativeAsset>,
    tokens: Option<&NativeAsset>,
) {
    apply_assets_with_icons(resp, request, style_table, tokens, None);
}

/// [`apply_assets`] including an optional `IconBundle` OTA payload.
pub fn apply_assets_with_icons(
    resp: &mut LayoutResponse,
    request: &NativeAssetRequest,
    style_table: Option<&NativeAsset>,
    tokens: Option<&NativeAsset>,
    icon_bundle: Option<&NativeAsset>,
) {
    resp.set_styles("");
    resp.set_protocol_epoch(PROTOCOL_EPOCH);
    resp.clear_style_table();
    resp.clear_tokens();
    resp.clear_icon_bundle();
    // Negotiated: `tokens_hash` names this platform's tokens.
    resp.clear_platform_tokens_hashes();
    match style_table {
        Some(asset) => {
            resp.set_styles_hash(asset.hash.as_str());
            if request.styles_hash.as_deref() != Some(asset.hash.as_str()) {
                resp.set_style_table(&*asset.bytes);
            }
        }
        None => {
            resp.set_styles_hash("");
            crate::aether_log!("⚠️ Native response without a StyleTable: no styles.latest.pb");
        }
    }
    match tokens {
        Some(asset) => {
            resp.set_tokens_hash(asset.hash.as_str());
            if request.tokens_hash.as_deref() != Some(asset.hash.as_str()) {
                resp.set_tokens(&*asset.bytes);
            }
        }
        None => {
            resp.set_tokens_hash("");
            crate::aether_log!(
                "⚠️ Native response without DesignTokens (platform {:?})",
                request.platform
            );
        }
    }
    match icon_bundle {
        Some(asset) => {
            resp.set_icon_bundle_hash(asset.hash.as_str());
            if request.icons_hash.as_deref() != Some(asset.hash.as_str()) {
                resp.set_icon_bundle(&*asset.bytes);
            }
        }
        None => {
            resp.set_icon_bundle_hash("");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_web_ssr::ProtoSerialize as _;

    fn asset(hash: &str, bytes: &[u8]) -> NativeAsset {
        NativeAsset { hash: hash.to_string(), bytes: Arc::from(bytes.to_vec()) }
    }

    fn request(styles: Option<&str>, tokens: Option<&str>) -> NativeAssetRequest {
        NativeAssetRequest {
            platform: Some("android".to_string()),
            styles_hash: styles.map(str::to_string),
            tokens_hash: tokens.map(str::to_string),
            icons_hash: None,
            protocol_epoch: Some(PROTOCOL_EPOCH),
        }
    }

    #[test]
    fn icon_bundle_is_attached_only_when_icons_hash_differs() {
        let icons = asset("ico12345", b"\x0a\x08ico12345");
        let mut req_missing = request(None, None);
        let mut resp1 = LayoutResponse::new();
        apply_assets_with_icons(&mut resp1, &req_missing, None, None, Some(&icons));
        assert_eq!(resp1.icon_bundle_hash().to_str().unwrap(), "ico12345");
        assert!(resp1.has_icon_bundle());

        req_missing.icons_hash = Some("ico12345".to_string());
        let mut resp2 = LayoutResponse::new();
        apply_assets_with_icons(&mut resp2, &req_missing, None, None, Some(&icons));
        assert_eq!(resp2.icon_bundle_hash().to_str().unwrap(), "ico12345");
        assert!(!resp2.has_icon_bundle());
    }

    #[test]
    fn assets_are_attached_only_when_the_client_hash_differs() {
        let sheet = asset("css1", b"\x0a\x03abc");
        let toks = asset("tok1", b"\x12\x02xy");
        let cases = [
            (None, None, true, true),
            (Some(sheet.hash.as_str()), Some(toks.hash.as_str()), false, false),
            (Some("stale"), Some(toks.hash.as_str()), true, false),
            (Some(sheet.hash.as_str()), Some("stale"), false, true),
        ];
        for (styles, tokens, want_sheet, want_tokens) in cases {
            let mut resp = LayoutResponse::new();
            resp.set_styles(".a { color: red }");
            apply_assets(&mut resp, &request(styles, tokens), Some(&sheet), Some(&toks));
            assert!(resp.styles().is_empty(), "native responses never carry CSS");
            assert_eq!(resp.styles_hash().to_str().unwrap(), sheet.hash);
            assert_eq!(resp.tokens_hash().to_str().unwrap(), toks.hash);
            assert_eq!(resp.has_style_table(), want_sheet, "{styles:?}");
            assert_eq!(resp.has_tokens(), want_tokens, "{tokens:?}");
            if want_sheet {
                assert_eq!(resp.style_table(), &*sheet.bytes);
            }
            assert!(resp.serialize().is_ok());
        }
    }

    #[test]
    fn unlinked_screens_get_a_route_table_over_the_app_table_and_linked_ones_are_kept() {
        let dir =
            std::env::temp_dir().join(format!("aether_native_assets_link_{}", std::process::id()));
        let rules_file = style_rules_path(&dir);
        std::fs::create_dir_all(rules_file.parent().unwrap()).unwrap();
        let mut rules = StyleSheet::new();
        for (name, opacity) in [("card", 0.5), ("wide", 0.25)] {
            let mut class = layout_rust_proto::StyleClass::new();
            class.set_class_name(name);
            class.base_style_mut().set_opacity(opacity);
            rules.classes_mut().push(class);
        }
        std::fs::write(&rules_file, &*rules.serialize().unwrap()).unwrap();
        let response = |classes: &[&str]| {
            let mut child = layout_rust_proto::UINode::new();
            child.set_id("child");
            for c in classes {
                child.class_selectors_mut().push(*c);
            }
            let mut root = layout_rust_proto::UINode::new();
            root.set_id("root");
            root.class_selectors_mut().push("card");
            root.children_mut().push(child);
            let mut screen = layout_rust_proto::UIScreen::new();
            screen.set_root(root);
            let mut resp = LayoutResponse::new();
            resp.set_visual_tree(&*screen.serialize().unwrap());
            resp
        };
        let linked =
            |resp: &LayoutResponse| layout_rust_proto::UIScreen::parse(resp.visual_tree()).unwrap();

        // No app table: the route table holds everything and names the screen.
        let mut resp = response(&["card"]);
        assert!(link_unlinked_screen(&mut resp, None, &dir));
        let screen = linked(&resp);
        assert_eq!(screen.root().style(), 1);
        assert_eq!(screen.route_styles().sets().len(), 1);
        assert_eq!(screen.route_styles().set_base(), 0);
        assert_eq!(
            screen.style_table_hash().to_str().unwrap(),
            screen.route_styles().styles_hash().to_str().unwrap()
        );

        // An app table holding `card`: only `wide` goes into the route table, above it.
        let mut builder = aether_styles::TableBuilder::new();
        let mut app_screen =
            aether_styles::ScreenBytes::parse(&response(&[]).visual_tree().to_vec()).unwrap();
        let mut index = aether_styles::RuleIndex::new();
        index.add_sheet(rules.as_view(), "app");
        app_screen.link(&index, &mut builder);
        let app = builder.finish();
        let app_asset = NativeAsset {
            hash: app.styles_hash().to_string(),
            bytes: Arc::from(app.serialize().unwrap().to_vec()),
        };
        let mut resp = response(&["wide"]);
        assert!(link_unlinked_screen(&mut resp, Some(&app_asset), &dir));
        let screen = linked(&resp);
        assert_eq!(screen.style_table_hash().to_str().unwrap(), app_asset.hash);
        assert_eq!(screen.root().style(), 1, "the app's set");
        let route = screen.route_styles();
        assert_eq!(route.app_table_hash().to_str().unwrap(), app_asset.hash);
        assert_eq!((route.set_base(), route.sets().len()), (1, 1));
        assert_eq!(screen.root().children().get(0).unwrap().style(), 2);
        // The response still names (and would attach) the app table, not the route table.
        apply_assets(&mut resp, &request(None, None), Some(&app_asset), None);
        assert_eq!(resp.styles_hash().to_str().unwrap(), app_asset.hash);

        // A screen whose styles the app table holds gets no route table.
        let mut resp = response(&[]);
        assert!(link_unlinked_screen(&mut resp, Some(&app_asset), &dir));
        assert!(!linked(&resp).has_route_styles());

        // A screen that indexes the served app table is left alone.
        assert!(!link_unlinked_screen(&mut resp, Some(&app_asset), &dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn responses_carry_the_protocol_epoch_and_other_epochs_are_refused() {
        let mut resp = LayoutResponse::new();
        apply_assets(&mut resp, &request(None, None), None, None);
        assert_eq!(resp.protocol_epoch(), PROTOCOL_EPOCH);

        let epoch = |value: Option<&str>| {
            let mut headers = axum::http::HeaderMap::new();
            if let Some(v) = value {
                headers.insert(PROTOCOL_EPOCH_HEADER, v.parse().unwrap());
            }
            NativeAssetRequest::from_headers(&headers, Some("android"))
        };
        assert!(!epoch(Some(&PROTOCOL_EPOCH.to_string())).epoch_mismatch());
        // A client that predates the header is served.
        assert!(!epoch(None).epoch_mismatch());
        assert!(epoch(Some("1")).epoch_mismatch());
        assert!(epoch(Some("garbage")).epoch_mismatch());
        let refused = epoch_mismatch_response(&epoch(Some("1")));
        assert_eq!(refused.status(), axum::http::StatusCode::UPGRADE_REQUIRED);
        assert_eq!(
            refused.headers().get(PROTOCOL_EPOCH_HEADER).unwrap(),
            PROTOCOL_EPOCH.to_string().as_str()
        );

        let mut flutter_headers = axum::http::HeaderMap::new();
        flutter_headers.insert(PLATFORM_HEADER, "Flutter".parse().unwrap());
        assert_eq!(
            NativeAssetRequest::from_headers(&flutter_headers, None).platform.as_deref(),
            Some("flutter")
        );

        let mut macos_headers = axum::http::HeaderMap::new();
        macos_headers.insert(PLATFORM_HEADER, "macOS".parse().unwrap());
        assert_eq!(
            NativeAssetRequest::from_headers(&macos_headers, None).platform.as_deref(),
            Some("macos")
        );
    }

    #[test]
    fn native_responses_carry_the_stripped_screen() {
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.class_selectors_mut().push("card");
        root.layout_style_mut().set_opacity(0.5);
        root.set_style(1);
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_root(root);
        screen.set_style_table_hash("app");
        let mut resp = LayoutResponse::new();
        resp.set_visual_tree(&*screen.serialize().unwrap());
        let dir =
            std::env::temp_dir().join(format!("aether_native_assets_strip_{}", std::process::id()));
        finalize_native_response(&mut resp, &request(None, None), &dir);
        let shipped = layout_rust_proto::UIScreen::parse(resp.visual_tree()).unwrap();
        assert_eq!(shipped.root().style(), 1);
        assert!(!shipped.root().has_layout_style());
        assert!(shipped.root().class_selectors().is_empty());
    }

    #[test]
    fn a_screen_is_linked_when_it_names_a_table_or_carries_no_inline_styles() {
        let bytes = |styled: bool, hash: &str| {
            let mut child = layout_rust_proto::UINode::new();
            child.set_id("child");
            if styled {
                child.hover_style_mut().layout_style_mut().set_opacity(0.5);
            }
            let mut root = layout_rust_proto::UINode::new();
            root.set_id("root");
            root.children_mut().push(child);
            let mut screen = layout_rust_proto::UIScreen::new();
            screen.set_root(root);
            screen.set_style_table_hash(hash);
            screen.serialize().unwrap().to_vec()
        };
        assert!(screen_is_linked(&bytes(false, "")), "nothing to style");
        assert!(screen_is_linked(&bytes(true, "app")), "linked");
        assert!(!screen_is_linked(&bytes(true, "")), "a nested inline variant, no table");
        assert!(screen_is_linked(&[]));
    }

    #[test]
    fn platform_header_wins_over_the_hint_and_unknown_platforms_are_dropped() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(PLATFORM_HEADER, "iOS".parse().unwrap());
        headers.insert(STYLES_HASH_HEADER, "abc".parse().unwrap());
        let req = NativeAssetRequest::from_headers(&headers, Some("android"));
        assert_eq!(req.platform.as_deref(), Some("ios"));
        assert_eq!(req.styles_hash.as_deref(), Some("abc"));
        assert_eq!(req.tokens_hash, None);

        let req = NativeAssetRequest::from_headers(&axum::http::HeaderMap::new(), Some("windows"));
        assert_eq!(req.platform, None);
    }

    #[test]
    fn served_files_are_identified_by_their_embedded_hash() {
        let dir = std::env::temp_dir().join(format!("aether_native_assets_{}", std::process::id()));
        let tokens_file = tokens_path(&dir, "android");
        assert!(tokens_file.ends_with("_aether/styles/tokens.android.latest.pb"));
        std::fs::create_dir_all(tokens_file.parent().unwrap()).unwrap();
        let mut tokens = DesignTokens::new();
        tokens.set_token_hash("abcd1234");
        std::fs::write(&tokens_file, &*tokens.serialize().unwrap()).unwrap();
        let (_, served) = current_assets(&dir, Some("android"));
        assert_eq!(served.unwrap().hash, "abcd1234");
        let (_, none) = current_assets(&dir, None);
        assert!(none.is_none());

        // A file that names no hash is not served.
        std::fs::write(&tokens_file, &*DesignTokens::new().serialize().unwrap()).unwrap();
        let (_, unnamed) = current_assets(&dir, Some("android"));
        assert!(unnamed.is_none());

        // When `tokens.macos.latest.pb` is absent, macOS falls back to `tokens.ios.latest.pb`;
        // when `tokens.macos.latest.pb` is present, it wins over `ios`.
        let ios_file = tokens_path(&dir, "ios");
        let mut ios_tokens = DesignTokens::new();
        ios_tokens.set_token_hash("ios11111");
        std::fs::write(&ios_file, &*ios_tokens.serialize().unwrap()).unwrap();
        let (_, macos_fallback) = current_assets(&dir, Some("macos"));
        assert_eq!(macos_fallback.unwrap().hash, "ios11111");

        let macos_file = tokens_path(&dir, "macos");
        let mut macos_tokens = DesignTokens::new();
        macos_tokens.set_token_hash("mac22222");
        std::fs::write(&macos_file, &*macos_tokens.serialize().unwrap()).unwrap();
        let (_, macos_override) = current_assets(&dir, Some("macos"));
        assert_eq!(macos_override.unwrap().hash, "mac22222");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tree_patches_are_linked_against_app_table_and_stripped_for_native() {
        let dir = std::env::temp_dir()
            .join(format!("aether_native_assets_patches_{}", std::process::id()));
        let rules_file = style_rules_path(&dir);
        let styles_file = style_table_path(&dir);
        std::fs::create_dir_all(rules_file.parent().unwrap()).unwrap();
        let mut rules = StyleSheet::new();
        for (name, opacity) in [("card", 0.5), ("suspense-ready", 0.75)] {
            let mut class = layout_rust_proto::StyleClass::new();
            class.set_class_name(name);
            class.base_style_mut().set_opacity(opacity);
            rules.classes_mut().push(class);
        }
        std::fs::write(&rules_file, &*rules.serialize().unwrap()).unwrap();

        // Build an app StyleTable that only contains `card` (style id 1).
        let mut index = aether_styles::RuleIndex::new();
        index.add_sheet(rules.as_view(), "app");
        let mut builder = aether_styles::TableBuilder::new();
        let mut seed_node = layout_rust_proto::UINode::new();
        seed_node.set_id("seed");
        seed_node.class_selectors_mut().push("card");
        aether_styles::link_tree(
            seed_node.as_mut(),
            &index,
            &aether_styles::LinkOptions::CSS,
            &mut builder,
        );
        let app_table = builder.finish();
        let app_hash = app_table.styles_hash().to_string();
        std::fs::write(&styles_file, &*app_table.serialize().unwrap()).unwrap();

        // Build a LayoutResponse with two unlinked TreePatches:
        // 1. InsertNode appending a node with `.card` (already in app_table -> style 1)
        // 2. UpdateNode replacing `#suspense-slot` with `.suspense-ready` (new -> style 2 in
        //    route_styles)
        let mut resp = LayoutResponse::new();
        let mut appended = layout_rust_proto::UINode::new();
        appended.set_id("feed-card-2");
        appended.class_selectors_mut().push("card");
        appended.layout_style_mut().set_opacity(0.5);
        let mut patch_insert = layout_rust_proto::TreePatch::new();
        patch_insert.insert_mut().set_parent_id("feed");
        patch_insert.insert_mut().set_index(-1);
        patch_insert.insert_mut().set_node(appended);
        resp.tree_patches_mut().patches_mut().push(patch_insert);

        let mut replaced = layout_rust_proto::UINode::new();
        replaced.set_id("suspense-slot");
        replaced.class_selectors_mut().push("suspense-ready");
        replaced.layout_style_mut().set_opacity(0.75);
        let mut patch_update = layout_rust_proto::TreePatch::new();
        patch_update.update_mut().set_node_id("suspense-slot");
        patch_update.update_mut().set_replace_children(true);
        patch_update.update_mut().set_node(replaced);
        resp.tree_patches_mut().patches_mut().push(patch_update);

        finalize_native_response(&mut resp, &request(Some(&app_hash), None), &dir);
        let _ = std::fs::remove_dir_all(&dir);

        assert!(!resp.has_style_table(), "client already holds app_hash");
        assert!(resp.has_route_styles(), "new class `suspense-ready` lands in route_styles");
        assert_eq!(resp.route_styles().app_table_hash().to_str().unwrap(), app_hash);
        assert_eq!(resp.route_styles().set_base(), 1);
        assert_eq!(resp.route_styles().sets().len(), 1);

        let p0 = resp.tree_patches().patches().get(0).unwrap().insert().node();
        assert_eq!(p0.style(), 1, "reuses app table set 1");
        assert!(!p0.has_layout_style(), "inline layout_style stripped for native");
        assert!(p0.class_selectors().is_empty(), "static class_selectors stripped for native");

        let p1 = resp.tree_patches().patches().get(1).unwrap().update().node();
        assert_eq!(p1.style(), 2, "indexes route_styles set 2");
        assert!(!p1.has_layout_style(), "inline layout_style stripped for native");
        assert!(p1.class_selectors().is_empty(), "static class_selectors stripped for native");
    }

    #[test]
    fn lfh_stripped_empty_visual_tree_stays_empty_on_finalize() {
        let dir = std::env::temp_dir()
            .join(format!("aether_native_assets_lfh_empty_{}", std::process::id()));
        let rules_file = style_rules_path(&dir);
        std::fs::create_dir_all(rules_file.parent().unwrap()).unwrap();
        let mut rules = StyleSheet::new();
        let mut class = layout_rust_proto::StyleClass::new();
        class.set_class_name("card");
        class.base_style_mut().set_opacity(0.5);
        rules.classes_mut().push(class);
        std::fs::write(&rules_file, &*rules.serialize().unwrap()).unwrap();

        let mut resp = LayoutResponse::new();
        resp.set_lfh("lfh_3Kd9rdNDFMW");
        // Empty visual_tree (stripped on LFH hit when carries_dynamic_state is true).
        finalize_native_response(&mut resp, &request(None, None), &dir);
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            resp.visual_tree().is_empty(),
            "LFH-stripped empty visual_tree must not be turned into a rootless UIScreen"
        );
    }
}
