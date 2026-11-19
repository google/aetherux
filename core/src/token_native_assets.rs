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

//! Native asset seed/OTA delivery, session scopes, and `LayoutStyle` token baking.

use super::*;

// ---------------------------------------------------------------------------
// Native asset delivery: the `StyleTable` and the platform `DesignTokens`.
//
// The app ships both as a `NativeAssetSeed`, loaded once at SDK init. The
// server attaches a newer copy to `LayoutResponse.style_table` / `tokens`
// only when the hash the client reported differs from its own; that copy
// (OTA) is persisted together with the seed hash it was delivered over, so a
// warm launch restores it and an app update (new seed) discards it. Every
// asset is identified by the hash it embeds (`StyleTable.styles_hash`,
// `DesignTokens.token_hash`), which also names its file
// (`aether_common::native_assets`).
// ---------------------------------------------------------------------------

/// Serializes tests that drive the process-global native asset state.
#[cfg(test)]
pub(crate) static NATIVE_ASSETS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Storage namespace for persisted OTA native assets, per wire protocol epoch
/// (`aether_common::PROTOCOL_EPOCH`): a table persisted by a client of another
/// epoch is never restored.
pub(crate) const NATIVE_ASSET_NAMESPACE: &str = "native_assets.e2";

/// The three native assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAssetKind {
    StyleTable,
    Tokens,
    IconBundle,
}

impl NativeAssetKind {
    pub(crate) const ALL: [NativeAssetKind; 3] =
        [NativeAssetKind::StyleTable, NativeAssetKind::Tokens, NativeAssetKind::IconBundle];

    pub(crate) fn payload_key(self) -> &'static str {
        match self {
            NativeAssetKind::StyleTable => "style_table",
            NativeAssetKind::Tokens => "tokens",
            NativeAssetKind::IconBundle => "icon_bundle",
        }
    }

    pub(crate) fn meta_key(self) -> &'static str {
        match self {
            NativeAssetKind::StyleTable => "style_table.meta",
            NativeAssetKind::Tokens => "tokens.meta",
            NativeAssetKind::IconBundle => "icon_bundle.meta",
        }
    }

    /// The hash `bytes` embed; `None` if they don't parse or name no hash.
    pub(crate) fn hash_of(self, bytes: &[u8]) -> Option<String> {
        let hash = match self {
            NativeAssetKind::StyleTable => {
                proto::StyleTable::parse(bytes).ok()?.styles_hash().to_string()
            }
            NativeAssetKind::Tokens => {
                proto::DesignTokens::parse(bytes).ok()?.token_hash().to_string()
            }
            NativeAssetKind::IconBundle => {
                proto::IconBundle::parse(bytes).ok()?.bundle_hash().to_string()
            }
        };
        (!hash.is_empty()).then_some(hash)
    }

    /// Replaces the active asset in its resolver with `bytes`, which
    /// [`Self::hash_of`] has accepted.
    pub(crate) fn activate(self, bytes: &[u8]) -> bool {
        let activated = match self {
            NativeAssetKind::StyleTable => GLOBAL_STYLE_TABLE
                .write()
                .map(|mut r| {
                    r.clear();
                    r.load_bytes(bytes).is_ok()
                })
                .unwrap_or(false),
            NativeAssetKind::Tokens => GLOBAL_TOKEN_RESOLVER
                .write()
                .map(|mut r| {
                    r.clear();
                    r.load_bytes(bytes).is_ok()
                })
                .unwrap_or(false),
            NativeAssetKind::IconBundle => GLOBAL_ICON_BUNDLE
                .write()
                .map(|mut r| {
                    r.clear();
                    r.load_bytes(bytes).is_ok()
                })
                .unwrap_or(false),
        };
        if activated {
            NATIVE_ASSETS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        activated
    }
}

/// Advances every time a native asset is activated.
pub(crate) static NATIVE_ASSETS_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// The native asset generation: hosts that memoise anything derived from
/// the active styles or tokens re-read it after a layout is applied and drop
/// the memo when it moved.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_native_assets_generation() -> u64 {
    NATIVE_ASSETS_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

#[derive(Default)]
pub(crate) struct NativeAssetSlot {
    /// Hash of the asset the app shipped with; empty without a seed.
    pub(crate) seed_hash: String,
    /// Hash of the asset currently loaded in the resolver.
    pub(crate) active_hash: String,
}

#[derive(Default)]
pub(crate) struct NativeAssetState {
    pub(crate) provider: Option<std::sync::Arc<dyn crate::AetherStorageProvider>>,
    /// The seed's platform (`android` / `ios`); selects the server's tokens.
    pub(crate) platform: String,
    pub(crate) style_table: NativeAssetSlot,
    pub(crate) tokens: NativeAssetSlot,
    pub(crate) icon_bundle: NativeAssetSlot,
}

impl NativeAssetState {
    pub(crate) fn slot(&self, kind: NativeAssetKind) -> &NativeAssetSlot {
        match kind {
            NativeAssetKind::StyleTable => &self.style_table,
            NativeAssetKind::Tokens => &self.tokens,
            NativeAssetKind::IconBundle => &self.icon_bundle,
        }
    }

    pub(crate) fn slot_mut(&mut self, kind: NativeAssetKind) -> &mut NativeAssetSlot {
        match kind {
            NativeAssetKind::StyleTable => &mut self.style_table,
            NativeAssetKind::Tokens => &mut self.tokens,
            NativeAssetKind::IconBundle => &mut self.icon_bundle,
        }
    }
}

lazy_static! {
    pub(crate) static ref NATIVE_ASSETS: RwLock<NativeAssetState> =
        RwLock::new(NativeAssetState::default());
}

/// A persisted OTA record: the asset's hash and the seed hash it superseded.
pub(crate) fn encode_meta(hash: &str, seed_hash: &str) -> Vec<u8> {
    format!("{hash}\n{seed_hash}").into_bytes()
}

pub(crate) fn decode_meta(bytes: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (hash, seed_hash) = text.split_once('\n')?;
    if hash.is_empty() {
        return None;
    }
    Some((hash.to_string(), seed_hash.to_string()))
}

pub(crate) fn forget_persisted(provider: &dyn crate::AetherStorageProvider, kind: NativeAssetKind) {
    let _ = provider.remove_item(NATIVE_ASSET_NAMESPACE.to_string(), kind.meta_key().to_string());
    let _ =
        provider.remove_item(NATIVE_ASSET_NAMESPACE.to_string(), kind.payload_key().to_string());
}

/// The persisted OTA bytes for `kind`, if they were delivered over the seed
/// identified by `seed_hash` and still match their recorded hash. Anything
/// else (an OTA from before an app update, a torn write) is deleted.
pub(crate) fn restore_persisted(
    provider: &dyn crate::AetherStorageProvider,
    kind: NativeAssetKind,
    seed_hash: &str,
) -> Option<(String, Vec<u8>)> {
    let meta = provider
        .get_item(NATIVE_ASSET_NAMESPACE.to_string(), kind.meta_key().to_string())
        .ok()
        .flatten()?;
    let restored = decode_meta(&meta).and_then(|(hash, recorded_seed)| {
        if recorded_seed != seed_hash {
            return None;
        }
        let payload = provider
            .get_item(NATIVE_ASSET_NAMESPACE.to_string(), kind.payload_key().to_string())
            .ok()
            .flatten()?;
        (kind.hash_of(&payload).as_deref() == Some(hash.as_str())).then_some((hash, payload))
    });
    if restored.is_none() {
        forget_persisted(provider, kind);
    }
    restored
}

/// Loads the install-time seed (a serialized `NativeAssetSeed`; empty when
/// the app ships none) and restores any OTA assets persisted over it.
///
/// Call once at SDK init, after the storage provider is attached and before
/// the first request, so that request reports real hashes.
pub fn load_native_seed(
    seed_bytes: &[u8],
    provider: Option<std::sync::Arc<dyn crate::AetherStorageProvider>>,
) -> bool {
    // The seed is the host app's; loading it into a session's scope would hand the session the
    // host's storage, and the host's own state is parked until the session ends.
    if native_assets_in_session() {
        aether_warn!("Native asset seed not loaded: a session is open");
        return false;
    }
    let mut seed = if seed_bytes.is_empty() {
        crate::repository_bundle_rust_proto::NativeAssetSeed::new()
    } else {
        match crate::repository_bundle_rust_proto::NativeAssetSeed::parse(seed_bytes) {
            Ok(seed) => seed,
            Err(_) => return false,
        }
    };
    // A seed of another wire protocol epoch holds a table this client would
    // misread: it is loaded as if the app shipped none (0 is unstamped).
    let epoch_ok =
        seed.protocol_epoch() == 0 || seed.protocol_epoch() == aether_common::PROTOCOL_EPOCH;
    if !epoch_ok {
        aether_warn!(
            "Native asset seed is protocol epoch {}; this client speaks {}",
            seed.protocol_epoch(),
            aether_common::PROTOCOL_EPOCH
        );
        let platform = seed.platform().to_str().unwrap_or_default().to_string();
        seed = crate::repository_bundle_rust_proto::NativeAssetSeed::new();
        seed.set_platform(platform);
    }
    let mut state = NativeAssetState {
        provider: provider.clone(),
        platform: seed.platform().to_str().unwrap_or_default().to_string(),
        ..NativeAssetState::default()
    };
    let mut ok = true;
    for kind in NativeAssetKind::ALL {
        let seed_payload: &[u8] = match kind {
            NativeAssetKind::StyleTable => seed.style_table(),
            NativeAssetKind::Tokens => seed.tokens(),
            NativeAssetKind::IconBundle => seed.icon_bundle(),
        };
        let seed_hash = if seed_payload.is_empty() {
            String::new()
        } else {
            match kind.hash_of(seed_payload) {
                Some(hash) => hash,
                None => {
                    ok = false;
                    String::new()
                }
            }
        };
        state.slot_mut(kind).seed_hash = seed_hash.clone();

        let restored = provider.as_deref().and_then(|p| restore_persisted(p, kind, &seed_hash));
        if let Some((hash, payload)) = restored {
            if kind.activate(&payload) {
                state.slot_mut(kind).active_hash = hash;
                continue;
            }
            if let Some(p) = provider.as_deref() {
                forget_persisted(p, kind);
            }
        }
        if seed_hash.is_empty() {
            continue;
        }
        if kind.activate(seed_payload) {
            state.slot_mut(kind).active_hash = seed_hash;
        } else {
            ok = false;
        }
    }
    if let Ok(mut global) = NATIVE_ASSETS.write() {
        *global = state;
    }
    ok && epoch_ok
}

/// Activates a native asset delivered on a `LayoutResponse` and persists it
/// for warm launches. An asset equal to the seed clears the persisted copy
/// instead, since the seed already provides it.
pub fn ingest_native_asset(kind: NativeAssetKind, bytes: &[u8]) -> bool {
    let Some(hash) = kind.hash_of(bytes) else {
        return false;
    };
    let (provider, seed_hash) = match NATIVE_ASSETS.read() {
        Ok(state) => {
            if state.slot(kind).active_hash == hash {
                return true;
            }
            (state.provider.clone(), state.slot(kind).seed_hash.clone())
        }
        Err(_) => return false,
    };
    if !kind.activate(bytes) {
        return false;
    }
    if let Ok(mut state) = NATIVE_ASSETS.write() {
        state.slot_mut(kind).active_hash = hash.clone();
    }
    if let Some(provider) = provider {
        if hash == seed_hash {
            forget_persisted(provider.as_ref(), kind);
        } else {
            // Payload first: a meta record never names bytes that are not
            // there, and `restore_persisted` re-verifies the hash anyway.
            let written = provider
                .set_item(
                    NATIVE_ASSET_NAMESPACE.to_string(),
                    kind.payload_key().to_string(),
                    bytes.to_vec(),
                    -1,
                )
                .is_ok()
                && provider
                    .set_item(
                        NATIVE_ASSET_NAMESPACE.to_string(),
                        kind.meta_key().to_string(),
                        encode_meta(&hash, &seed_hash),
                        -1,
                    )
                    .is_ok();
            if !written {
                forget_persisted(provider.as_ref(), kind);
            }
        }
    }
    true
}

/// Uses `provider` for persistence when no seed load attached one.
pub fn attach_native_asset_provider(provider: std::sync::Arc<dyn crate::AetherStorageProvider>) {
    // A session's scope never persists: the provider is the host app's storage.
    if native_assets_in_session() {
        return;
    }
    if let Ok(mut state) = NATIVE_ASSETS.write() {
        if state.provider.is_none() {
            state.provider = Some(provider);
        }
    }
}

/// The hash of the active asset of `kind`; empty when none is loaded.
pub fn active_native_asset_hash(kind: NativeAssetKind) -> String {
    NATIVE_ASSETS.read().map(|s| s.slot(kind).active_hash.clone()).unwrap_or_default()
}

/// The platform whose design tokens this client renders with, reported to
/// the server in `X-Aether-Platform` and used to pick a static layout's
/// `tokens.<platform>.<hash>.pb`: [`native_platform`], except that Flutter
/// uses the tokens of the OS it runs on (iOS, macOS, else Android's Material
/// set), so a Flutter app looks like the platform's own apps.
pub(crate) fn token_platform() -> String {
    let platform = native_platform();
    if platform.eq_ignore_ascii_case("flutter") {
        host_os_token_platform().to_string()
    } else {
        platform
    }
}

/// The token platform of the OS this build targets (see [`token_platform`]).
fn host_os_token_platform() -> &'static str {
    if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "android"
    }
}

/// The platform reported to the server: the seed's, else the build target's.
pub(crate) fn native_platform() -> String {
    let seeded = NATIVE_ASSETS.read().map(|s| s.platform.clone()).unwrap_or_default();
    if !seeded.is_empty() {
        return seeded;
    }
    if cfg!(target_os = "android") {
        "android".to_string()
    } else if cfg!(target_os = "ios") {
        "ios".to_string()
    } else if cfg!(target_os = "macos") {
        "macos".to_string()
    } else {
        String::new()
    }
}

/// The request headers every native layout request carries so the server
/// can skip assets the client already holds. This is the only place they
/// are produced; hosts merge the map into their requests verbatim.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_native_asset_headers() -> HashMap<String, String> {
    use aether_common::native_assets::{
        ICONS_HASH_HEADER, PLATFORM_HEADER, PROTOCOL_EPOCH_HEADER, STYLES_HASH_HEADER,
        TOKENS_HASH_HEADER,
    };
    let mut headers = HashMap::new();
    headers.insert(PROTOCOL_EPOCH_HEADER.to_string(), aether_common::PROTOCOL_EPOCH.to_string());
    let styles = active_native_asset_hash(NativeAssetKind::StyleTable);
    if !styles.is_empty() {
        headers.insert(STYLES_HASH_HEADER.to_string(), styles);
    }
    let tokens = active_native_asset_hash(NativeAssetKind::Tokens);
    if !tokens.is_empty() {
        headers.insert(TOKENS_HASH_HEADER.to_string(), tokens);
    }
    let icons = active_native_asset_hash(NativeAssetKind::IconBundle);
    if !icons.is_empty() {
        headers.insert(ICONS_HASH_HEADER.to_string(), icons);
    }
    let platform = token_platform();
    if !platform.is_empty() {
        headers.insert(PLATFORM_HEADER.to_string(), platform);
    }
    headers
}

// ---------------------------------------------------------------------------
// Session scopes.
//
// A developer host opens an app from another origin in a session of its own
// (route_trust_followups.md, #1). That app's styles and tokens must never
// reach the host: not its screens, and not the OTA copies it persists for
// warm launches. Everything above reads one active scope (the globals), and
// while a session is open the host is not on screen, so a session swaps
// scopes rather than threading a scope through every resolver: beginning
// one parks the host's resolvers and state and installs an empty scope with
// no storage provider; ending it drops the session's scope and restores the
// host's exactly. The session's server attaches whatever its screens need,
// since the empty scope reports no hashes.
//
// Each session scope has an id. A session's viewports are tagged with it
// (`AetherHostState::native_asset_scope`), and their ingestion goes through
// [`ingest_native_asset_in_scope`], which holds the same lock as beginning
// and ending a session: a response for a session that has since closed (a
// request still in flight) is refused instead of landing in the host's
// restored scope. Untagged ingestion (scope 0, the host's viewports and
// hosts that know nothing of sessions) goes to whichever scope is active:
// what the host ingests while a session is open is discarded with it, and
// the host's next request reports its restored hashes so the server sends
// what changed. That direction is the trusted host reaching the session it
// opened, never the reverse.
// ---------------------------------------------------------------------------

/// The parked scope of the host while a session is open.
pub(crate) struct NativeAssetScope {
    pub(crate) tokens: CoreTokenResolver,
    pub(crate) styles: CoreStyleTable,
    pub(crate) icons: CoreIconBundle,
    pub(crate) state: NativeAssetState,
}

#[derive(Default)]
pub(crate) struct NativeAssetSessions {
    /// The host's scope, parked while a session is open.
    pub(crate) host: Option<NativeAssetScope>,
    /// The open session's scope id; 0 when none is open.
    pub(crate) active: u64,
    /// The last scope id handed out (ids start at 1).
    pub(crate) last: u64,
}

lazy_static! {
    pub(crate) static ref NATIVE_ASSET_SESSIONS: std::sync::Mutex<NativeAssetSessions> =
        std::sync::Mutex::new(NativeAssetSessions::default());
}

pub(crate) fn native_assets_in_session() -> bool {
    NATIVE_ASSET_SESSIONS.lock().map(|s| s.host.is_some()).unwrap_or(true)
}

/// [`ingest_native_asset`] for a viewport of scope `scope`: 0 ingests into
/// the active scope; a session's id ingests only while that session is open.
pub fn ingest_native_asset_in_scope(scope: u64, kind: NativeAssetKind, bytes: &[u8]) -> bool {
    let Ok(sessions) = NATIVE_ASSET_SESSIONS.lock() else {
        return false;
    };
    if scope != 0 && sessions.active != scope {
        aether_warn!("Ignored a {} for a closed session", kind.payload_key());
        return false;
    }
    // Held across the ingest so a session cannot begin or end half-way through it.
    let ingested = ingest_native_asset(kind, bytes);
    drop(sessions);
    ingested
}

/// Swaps each global with `next` one lock at a time (resolvers read one
/// another while styling, so holding all write locks could deadlock)
/// and returns what was active.
pub(crate) fn swap_native_asset_scope(next: NativeAssetScope) -> Option<NativeAssetScope> {
    let tokens = std::mem::replace(&mut *GLOBAL_TOKEN_RESOLVER.write().ok()?, next.tokens);
    let styles = std::mem::replace(&mut *GLOBAL_STYLE_TABLE.write().ok()?, next.styles);
    let icons = std::mem::replace(&mut *GLOBAL_ICON_BUNDLE.write().ok()?, next.icons);
    let state = std::mem::replace(&mut *NATIVE_ASSETS.write().ok()?, next.state);
    NATIVE_ASSETS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    Some(NativeAssetScope { tokens, styles, icons, state })
}

/// Begins a session: parks the host's styles, tokens, icons and native asset state
/// and gives the session an empty scope that reports the same platform and
/// never persists. Returns the session's scope id, to tag its viewports with
/// (0 on failure: don't open the session). Beginning while a session is open
/// replaces that session's scope, whose id is then refused; the host's stays
/// parked.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_native_assets_begin_session() -> u64 {
    let Ok(mut sessions) = NATIVE_ASSET_SESSIONS.lock() else {
        return 0;
    };
    let platform = NATIVE_ASSETS.read().map(|s| s.platform.clone()).unwrap_or_default();
    let fresh = NativeAssetScope {
        tokens: CoreTokenResolver::new(),
        styles: CoreStyleTable::new(),
        icons: CoreIconBundle::new(),
        state: NativeAssetState { platform, ..NativeAssetState::default() },
    };
    let Some(outgoing) = swap_native_asset_scope(fresh) else {
        return 0;
    };
    if sessions.host.is_none() {
        sessions.host = Some(outgoing);
    }
    sessions.last += 1;
    sessions.active = sessions.last;
    sessions.active
}

/// Ends the session: discards its scope and restores the host's. Returns
/// false when no session was open.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_native_assets_end_session() -> bool {
    let Ok(mut sessions) = NATIVE_ASSET_SESSIONS.lock() else {
        return false;
    };
    let Some(host) = sessions.host.take() else {
        return false;
    };
    sessions.active = 0;
    swap_native_asset_scope(host).is_some()
}

/// A native asset a layout names that this client does not hold and the
/// layout does not carry. The host fetches `path` (relative to its server or
/// static host base URL) and hands the bytes to
/// [`aether_ingest_fetched_native_asset`] before mounting the layout, so a
/// screen never renders with stale styles and then restyles.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
pub struct NativeAssetFetch {
    /// `style_table` or `tokens`.
    pub kind: String,
    /// The hash the layout names; the fetched asset must embed it.
    pub hash: String,
    /// The bundler's file for that version, e.g.
    /// `_aether/styles/styles.<hash>.pb` or
    /// `_aether/styles/tokens.<platform>.<hash>.pb`.
    pub path: String,
}

impl NativeAssetKind {
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.payload_key() == key)
    }
}

/// The assets `response` names that must be fetched before it is mounted:
/// those whose hash differs from the active one and whose bytes the response
/// does not carry. A negotiated response attaches every stale asset, so this
/// is only ever non-empty for a static `<route>.pb`, which names the current
/// versions (`styles_hash`, and `platform_tokens_hashes` for this platform)
/// without carrying them. Each `path` is under the response's `base_path`
/// (`aether_common::route_url::asset_url`), rooted: `/site/_aether/styles/...`.
pub fn native_assets_to_fetch(response: &proto::LayoutResponse) -> Vec<NativeAssetFetch> {
    use aether_common::native_assets::{
        icons_bundle_file_name, style_table_file_name, tokens_file_name, ICONS_DIR, STYLES_DIR,
    };
    let base_path = response.base_path().to_str().unwrap_or_default();
    let asset_path = |file: String| {
        aether_common::route_url::asset_url(&format!("{STYLES_DIR}/{file}"), base_path)
    };
    let mut fetches = Vec::new();
    let styles_hash = response.styles_hash().to_str().unwrap_or_default();
    if !styles_hash.is_empty()
        && !response.has_style_table()
        && active_native_asset_hash(NativeAssetKind::StyleTable) != styles_hash
    {
        fetches.push(NativeAssetFetch {
            kind: NativeAssetKind::StyleTable.payload_key().to_string(),
            hash: styles_hash.to_string(),
            path: asset_path(style_table_file_name(styles_hash)),
        });
    }
    let platform = token_platform();
    if !platform.is_empty() && !response.has_tokens() {
        let per_platform = response.platform_tokens_hashes();
        let platform_hash = match platform.as_str() {
            "android" => per_platform.android().to_str().unwrap_or_default(),
            "ios" => per_platform.ios().to_str().unwrap_or_default(),
            "macos" => {
                let macos_h = per_platform.macos().to_str().unwrap_or_default();
                if macos_h.is_empty() {
                    per_platform.ios().to_str().unwrap_or_default()
                } else {
                    macos_h
                }
            }
            _ => per_platform.web().to_str().unwrap_or_default(),
        };
        let tokens_hash = if platform_hash.is_empty() {
            response.tokens_hash().to_str().unwrap_or_default()
        } else {
            platform_hash
        };
        if !tokens_hash.is_empty()
            && active_native_asset_hash(NativeAssetKind::Tokens) != tokens_hash
        {
            fetches.push(NativeAssetFetch {
                kind: NativeAssetKind::Tokens.payload_key().to_string(),
                hash: tokens_hash.to_string(),
                path: asset_path(tokens_file_name(&platform, tokens_hash)),
            });
        }
    }
    let icon_hash = response.icon_bundle_hash().to_str().unwrap_or_default();
    if !icon_hash.is_empty()
        && !response.has_icon_bundle()
        && active_native_asset_hash(NativeAssetKind::IconBundle) != icon_hash
    {
        let file = icons_bundle_file_name(icon_hash);
        fetches.push(NativeAssetFetch {
            kind: NativeAssetKind::IconBundle.payload_key().to_string(),
            hash: icon_hash.to_string(),
            path: aether_common::route_url::asset_url(&format!("{ICONS_DIR}/{file}"), base_path),
        });
    }
    fetches
}

/// [`native_assets_to_fetch`] for serialized layout bytes; empty when they
/// are not a `LayoutResponse` envelope (a bare `UIScreen` names no assets).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_native_assets_to_fetch(layout_bytes: Vec<u8>) -> Vec<NativeAssetFetch> {
    crate::upb_parser::parse_layout_envelope(&layout_bytes)
        .map(|response| native_assets_to_fetch(&response))
        .unwrap_or_default()
}

/// Activates (and persists) an asset the host fetched for a
/// [`NativeAssetFetch`]. Rejects bytes that don't embed `hash`, so a wrong or
/// truncated download never replaces the active asset.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_ingest_fetched_native_asset(kind: String, hash: String, bytes: Vec<u8>) -> bool {
    aether_ingest_fetched_native_asset_in_scope(0, kind, hash, bytes)
}

/// [`aether_ingest_fetched_native_asset`] for a viewport of native asset
/// scope `scope` (see [`ingest_native_asset_in_scope`]).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_ingest_fetched_native_asset_in_scope(
    scope: u64,
    kind: String,
    hash: String,
    bytes: Vec<u8>,
) -> bool {
    let Some(kind) = NativeAssetKind::from_key(&kind) else {
        return false;
    };
    if kind.hash_of(&bytes).as_deref() != Some(hash.as_str()) {
        aether_warn!("Fetched {} does not embed hash {hash}; ignored", kind.payload_key());
        return false;
    }
    ingest_native_asset_in_scope(scope, kind, &bytes)
}

/// Fetches and activates every asset `layout_bytes` needs before it can be
/// mounted, through `fetch` (which resolves a [`NativeAssetFetch::path`] and
/// returns the body, or `None` on failure). Returns whether every needed
/// asset is now active; on `false` the caller still mounts, with the assets
/// it has.
pub fn prepare_native_assets(layout_bytes: &[u8], fetch: &dyn Fn(&str) -> Option<Vec<u8>>) -> bool {
    let Some(response) = crate::upb_parser::parse_layout_envelope(layout_bytes) else {
        return true;
    };
    let mut complete = true;
    for needed in native_assets_to_fetch(&response) {
        let ingested = fetch(&needed.path).is_some_and(|bytes| {
            aether_ingest_fetched_native_asset(needed.kind.clone(), needed.hash.clone(), bytes)
        });
        complete &= ingested;
    }
    complete
}

pub(crate) fn parse_hex_color(hex: &str) -> Result<u32, ()> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let Ok(val) = u32::from_str_radix(clean, 16) {
            return Ok(0xFF000000 | val);
        }
    } else if clean.len() == 8 {
        if let Ok(val) = u32::from_str_radix(clean, 16) {
            return Ok(val);
        }
    }
    Err(())
}

pub(crate) fn parse_dimension_token_str(raw: &str) -> Option<f32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rem) = s.strip_suffix("rem") {
        return rem.trim().parse::<f32>().ok().map(|v| v * 16.0);
    }
    for suffix in ["px", "dp", "sp"] {
        if let Some(num) = s.strip_suffix(suffix) {
            return num.trim().parse::<f32>().ok();
        }
    }
    s.parse::<f32>().ok()
}

/// Resolves a dimension token key from `GLOBAL_TOKEN_RESOLVER` (in a single
/// lookup since aliases are pre-indexed) or built-in `space-<N>` /
/// `sys-spacing-*` fallbacks: [`resolve_dimension_token_key`] without theme
/// variables. Takes the resolver read lock for the lookup.
pub fn resolve_dimension_token_or_builtin(key: &str) -> Option<f32> {
    if key.is_empty() {
        return None;
    }
    match GLOBAL_TOKEN_RESOLVER.read() {
        Ok(resolver) => resolve_dimension_token_key(key, Some(&resolver), None),
        Err(_) => resolve_dimension_token_key(key, None, None),
    }
}

/// The one dimension-token resolution order shared by every Rust consumer
/// (the flat scene build's held tokens, `GlobalTokens`, `CoreColorTokens`),
/// mirroring Kotlin `resolveTokenKeyToDp` (UpbTree.kt):
///
/// 1. a theme variable under `key`, `--clean` or `clean`, parsed as `resolveThemeSize` does (an
///    unparsable value is `None`, not a fall through, as on Kotlin);
/// 2. the token bundle (`TokenResolver.resolveDimensionOrNull`: aliases are pre-indexed, a negative
///    value means absent);
/// 3. the built-in `space-<N>` (`N * 4`) and `sys-spacing-*` scales.
///
/// Takes no lock: the caller passes the resolver it already holds (or
/// `None` to skip the bundle).
pub fn resolve_dimension_token_key(
    key: &str,
    resolver: Option<&CoreTokenResolver>,
    theme: Option<&HashMap<String, String>>,
) -> Option<f32> {
    if key.is_empty() {
        return None;
    }
    let clean = key.strip_prefix("--").unwrap_or(key);
    if let Some(theme) = theme {
        let value = theme
            .get(key)
            .or_else(|| theme.get(&format!("--{clean}")))
            .or_else(|| theme.get(clean));
        if let Some(value) = value {
            return resolve_theme_size(value, theme);
        }
    }
    if let Some(dp) = resolver.and_then(|r| r.resolve_dimension_by_key(key)) {
        if dp >= 0.0 {
            return Some(dp);
        }
    }
    builtin_spacing_dp(clean)
}

/// The built-in spacing scale of `resolveTokenKeyToDp` for a key without its
/// `--` prefix: `space-<N>` is `N * 4` dp, `sys-spacing-<size>` the M3 scale
/// (an unknown size is 0 dp, as on Kotlin). The dotted spellings are the
/// token pipeline's aliases of the same keys.
pub(crate) fn builtin_spacing_dp(clean: &str) -> Option<f32> {
    if let Some(rest) = clean.strip_prefix("space-").or_else(|| clean.strip_prefix("space.")) {
        if let Ok(n) = rest.parse::<i32>() {
            return Some((n * 4) as f32);
        }
    }
    if let Some(rest) =
        clean.strip_prefix("sys-spacing-").or_else(|| clean.strip_prefix("sys.spacing."))
    {
        return Some(match rest {
            "xxs" => 2.0,
            "xs" => 4.0,
            "small" => 8.0,
            "medium" => 16.0,
            "large" => 24.0,
            "xl" => 32.0,
            "xxl" => 48.0,
            _ => 0.0,
        });
    }
    None
}

/// Kotlin `resolveThemeSize` (PlatformAdapters.kt) for a theme variable's
/// value, in dp: `var(--name)` resolves through the theme (`<number>[px|dp]`),
/// else the built-in spacing scale; anything else is `parseSize`
/// (`<number>`, `<number>px`, `<number>dp` or `<number>rem` at 16 dp).
pub(crate) fn resolve_theme_size(value: &str, theme: &HashMap<String, String>) -> Option<f32> {
    let clean = value.trim();
    if let Some(rest) = clean.strip_prefix("var(") {
        let name = rest.split(')').next().unwrap_or(rest);
        if let Some(resolved) = theme.get(name) {
            let resolved = resolved.trim();
            let num = resolved
                .strip_suffix("px")
                .or_else(|| resolved.strip_suffix("dp"))
                .unwrap_or(resolved);
            return num.trim().parse::<f32>().ok();
        }
        if let Some(clean_name) = name.strip_prefix("--") {
            if clean_name.starts_with("space-") || clean_name.starts_with("sys-spacing-") {
                if let Some(dp) = builtin_spacing_dp(clean_name) {
                    return Some(dp);
                }
            }
        }
    }
    parse_theme_size_str(clean)
}

/// Kotlin `parseSize` (PlatformAdapters.kt), in dp.
pub(crate) fn parse_theme_size_str(s: &str) -> Option<f32> {
    let clean = s.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return None;
    }
    if let Some(rem) = clean.strip_suffix("rem") {
        return Some(16.0 * rem.trim().parse::<f32>().unwrap_or(1.0));
    }
    let num = clean.strip_suffix("px").or_else(|| clean.strip_suffix("dp")).unwrap_or(&clean);
    num.trim().parse::<f32>().ok()
}

/// Whether a resolved `TextStyle.line_height` token is an `em` multiple
/// rather than an `sp` length: a `leading*` key with a value of at most 4 (a
/// unitless CSS `line-height`). The one rule for the eager slot typography
/// (`upb_node_tree.rs`), the in-place style resolution below, the lazy
/// FastText path (`fast_text.rs`) and Kotlin `lineHeightFromToken` (UpbTree.kt).
pub fn line_height_token_is_em(key: &str, value: f32) -> bool {
    key.contains("leading") && value <= 4.0
}

/// Resolves a color token key from `GLOBAL_TOKEN_RESOLVER` (aliases are pre-indexed), for the
/// active token theme.
pub fn resolve_loaded_color_token(key: &str) -> Option<u32> {
    resolve_loaded_color_themes(key).map(|v| v[active_token_theme().index()])
}

/// A loaded color token's value in every [`TokenTheme`]
/// ([`CoreTokenResolver::resolve_color_themes`]).
pub fn resolve_loaded_color_themes(key: &str) -> Option<[u32; TokenTheme::COUNT]> {
    if key.is_empty() {
        return None;
    }
    GLOBAL_TOKEN_RESOLVER.read().ok()?.resolve_color_themes(key)
}

/// A `ColorValue`'s ARGB: its literal, else its loaded token, else its
/// `fallback`, as CSS resolves `var(--x, fallback)`. `None` when none of them
/// resolve (the colour is unset).
pub fn resolve_color_value_or_fallback(cv: proto::ColorValueView<'_>) -> Option<u32> {
    if cv.has_argb() {
        return Some(cv.argb());
    }
    if cv.has_token_key() {
        if let Some(argb) = resolve_loaded_color_token(cv.token_key().to_str().unwrap_or("")) {
            return Some(argb);
        }
    }
    if cv.has_fallback() {
        return resolve_color_value_or_fallback(cv.fallback());
    }
    None
}

/// The layers of a `shadow` token's CSS value (`0 1px 3px rgba(0, 0, 0, 0.06), ...`), or none
/// for `none`. `None` when the value is not a literal shadow list (e.g. another token).
pub(crate) fn parse_shadow_token_layers(value: &str) -> Option<Vec<proto::BoxShadowInfo>> {
    let value = value.trim();
    if value == "none" {
        return Some(Vec::new());
    }
    if value.is_empty() || value.starts_with("var(") || value.starts_with("--") {
        return None;
    }
    let mut ls = proto::LayoutStyle::new();
    aether_style_kv::apply_layout_style_kv_owned(
        &mut ls,
        "box-shadow",
        value,
        aether_style_kv::UntypedPolicy::Drop,
    );
    let layers: Vec<_> = ls.box_shadows().iter().map(|s| s.to_owned()).collect();
    // A layer still naming a token would never resolve: the value was not a literal list.
    let literal = layers.iter().all(|s| !s.color().has_token_key());
    (literal && !layers.is_empty()).then_some(layers)
}

/// Whether `s` is a shadow written as a design token (`box-shadow: var(--shadow-1)`): only its
/// color names the token, which carries the whole shadow.
pub(crate) fn is_shadow_token_entry(s: proto::BoxShadowInfoView<'_>) -> bool {
    s.has_color()
        && (s.color().has_token_key() || s.color().has_token_id())
        && !s.has_offset_x()
        && !s.has_offset_y()
        && !s.has_blur_radius()
        && !s.has_spread_radius()
}

/// Replaces each `box-shadow` written as a `shadow` design token with the token's layers (none
/// for `none`), for `bake`'s theme. Under [`ThemeBake::KeepThemed`], a token whose layers differ
/// between themes stays a `token_key` for [`bake_own_style`]. An unknown token is left as is.
/// Returns whether any expanded token differs between themes.
pub(crate) fn expand_shadow_tokens(
    mut ls: proto::LayoutStyleMut<'_>,
    tokens: &[String],
    bake: ThemeBake,
) -> bool {
    let has_box = ls.box_shadows().iter().any(is_shadow_token_entry);
    let has_text =
        ls.has_text_style() && ls.text_style().text_shadows().iter().any(is_shadow_token_entry);
    if !has_box && !has_text {
        return false;
    }
    let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() else {
        return false;
    };
    let name_of = |id: u32| (id >= 1).then(|| tokens.get(id as usize - 1)).flatten().cloned();
    let mut themed = false;
    let mut expand_one =
        |s: proto::BoxShadowInfoView<'_>, keep_none: bool, out: &mut Vec<proto::BoxShadowInfo>| {
            if !is_shadow_token_entry(s) {
                out.push(s.to_owned());
                return;
            }
            let c = s.color();
            let key = if c.has_token_id() {
                name_of(c.token_id())
            } else {
                c.token_key().to_str().ok().map(str::to_string)
            };
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                out.push(s.to_owned());
                return;
            };
            let keep_as_key = |out: &mut Vec<proto::BoxShadowInfo>, k: &str| {
                let mut kept = proto::BoxShadowInfo::new();
                kept.color_mut().set_token_key(k);
                if s.inset() {
                    kept.set_inset(true);
                }
                out.push(kept);
            };
            let Some(themes) = resolver.resolve_shadow_themes(&key) else {
                keep_as_key(out, &key);
                return;
            };
            let bytes = |layers: &[proto::BoxShadowInfo]| {
                layers.iter().map(|l| l.serialize().unwrap_or_default()).collect::<Vec<_>>()
            };
            let base = bytes(themes[0]);
            let varies = themes.iter().any(|t| bytes(t) != base);
            let layers = match bake {
                _ if !varies => themes[0],
                ThemeBake::Theme(theme) => {
                    themed = true;
                    themes[theme.index()]
                }
                ThemeBake::KeepThemed => {
                    themed = true;
                    keep_as_key(out, &key);
                    return;
                }
            };
            if layers.is_empty() && keep_none {
                // Keep an explicit `none` marker on `text_shadows` so `text-shadow: none` blocks
                // ancestor `text-shadow` inheritance.
                keep_as_key(out, "none");
            } else {
                out.extend(layers.iter().map(|l| l.to_owned()));
            }
        };
    let box_out = if has_box {
        let mut out = Vec::new();
        for s in ls.box_shadows().iter() {
            expand_one(s, false, &mut out);
        }
        Some(out)
    } else {
        None
    };
    let text_out = if has_text {
        let mut out = Vec::new();
        for s in ls.text_style().text_shadows().iter() {
            expand_one(s, true, &mut out);
        }
        Some(out)
    } else {
        None
    };
    drop(resolver);
    if let Some(out) = box_out {
        let mut shadows = ls.box_shadows_mut();
        shadows.clear();
        for s in out {
            shadows.push(s);
        }
    }
    if let Some(out) = text_out {
        let mut ts = ls.text_style_mut();
        let mut shadows = ts.text_shadows_mut();
        shadows.clear();
        for s in out {
            shadows.push(s);
        }
    }
    themed
}

/// The first token of `fallback`'s chain (`var(--x, var(--y, var(--z)))`) that the loaded tokens
/// define, with its value in every theme. `None` when the chain reaches a literal color, or ends,
/// before a loaded token.
fn fallback_color_token_themes(
    fallback: proto::ColorValueView<'_>,
    has_fallback: bool,
) -> Option<(String, [u32; TokenTheme::COUNT])> {
    let mut cv = has_fallback.then_some(fallback)?;
    loop {
        if cv.has_argb() {
            return None;
        }
        if cv.has_token_key() {
            let key = cv.token_key().to_str().unwrap_or_default();
            if let Some(v) = resolve_loaded_color_themes(key) {
                return Some((key.to_string(), v));
            }
        }
        if !cv.has_fallback() {
            return None;
        }
        cv = cv.fallback();
    }
}

/// How [`resolve_style_tokens`] treats a color token whose value differs between token themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeBake {
    /// Bake the given theme's value: a shared style, which the core re-resolves per theme.
    Theme(TokenTheme),
    /// Leave it a `token_key`: a node's own style, the theme-independent source the render tree
    /// bakes per theme ([`bake_own_style`]). Renderers never see these keys.
    KeepThemed,
}

/// Resolves the design token references in `ls` -- `token_key`s, and `token_id`s naming `tokens`
/// (a linked facet's dictionary) -- into inline `dp` / `argb` values where
/// `GLOBAL_TOKEN_RESOLVER` (or the built-in spacing scale) knows them, so mounted nodes need no
/// runtime token lookups or JNI string allocations. A `token_id` left unresolved (unknown, or a
/// themed color under [`ThemeBake::KeepThemed`]) becomes its `token_key`, which renderers
/// resolve. Returns whether any color differs between token themes.
pub fn resolve_style_tokens(
    mut ls: proto::LayoutStyleMut<'_>,
    tokens: &[String],
    bake: ThemeBake,
) -> bool {
    use aether_style_kv::{for_each_token_value, TokenValue};
    let name_of = |id: u32| (id >= 1).then(|| tokens.get(id as usize - 1)).flatten().cloned();
    // A typography `token_key` first: it writes sub-token `token_key`s the visit below resolves.
    expand_typography_token(protobuf::AsMut::as_mut(&mut ls));
    // First, so the shadow colors the visit below resolves are the expanded layers' own.
    let mut themed = expand_shadow_tokens(protobuf::AsMut::as_mut(&mut ls), tokens, bake);
    for_each_token_value(ls, &mut |v| match v {
        TokenValue::Color(mut c) => {
            let from_id = c.has_token_id();
            let key = if from_id {
                name_of(c.token_id())
            } else if c.has_token_key() {
                c.token_key().to_str().ok().map(str::to_string)
            } else {
                None
            };
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                return;
            };
            // An unknown token (`var(--button-primary-bg, var(--color-primary))` with no role
            // token) takes the first token of its fallback chain that is loaded, theme by theme,
            // as CSS resolves `var(--x, var(--y))` in each theme.
            let (key, values, rekeyed) = match resolve_loaded_color_themes(&key) {
                Some(v) => (key, Some(v), false),
                None => match fallback_color_token_themes(c.fallback(), c.has_fallback()) {
                    Some((k, v)) => (k, Some(v), true),
                    None => (key, None, false),
                },
            };
            let varies = values.is_some_and(|v| v.iter().any(|x| *x != v[0]));
            if rekeyed {
                c.clear_fallback();
            }
            match (values, bake) {
                (Some(v), _) if !varies => c.set_argb(v[0]),
                (Some(v), ThemeBake::Theme(theme)) => {
                    themed = true;
                    c.set_argb(v[theme.index()]);
                }
                (Some(_), ThemeBake::KeepThemed) => {
                    themed = true;
                    if from_id || rekeyed {
                        c.set_token_key(key);
                    }
                }
                (None, _) => {
                    // An unknown token takes its fallback (CSS `var(--x, fallback)`).
                    let fallback = c
                        .has_fallback()
                        .then(|| resolve_color_value_or_fallback(c.fallback()))
                        .flatten();
                    if let Some(argb) = fallback {
                        c.set_argb(argb);
                        c.clear_fallback();
                    } else if from_id {
                        c.set_token_key(key);
                    }
                }
            }
        }
        TokenValue::Dimension(mut d) => {
            let from_id = d.has_token_id();
            let key = if from_id {
                name_of(d.token_id())
            } else if d.has_token_key() {
                d.token_key().to_str().ok().map(str::to_string)
            } else {
                None
            };
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                return;
            };
            match resolve_dimension_token_or_builtin(&key) {
                Some(dp) => d.set_dp(dp),
                None if from_id => d.set_token_key(key),
                None => {}
            }
        }
        TokenValue::LineHeight(mut lh) => {
            let from_id = lh.has_token_id();
            let key = if from_id {
                name_of(lh.token_id())
            } else if lh.has_token_key() {
                lh.token_key().to_str().ok().map(str::to_string)
            } else {
                None
            };
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                return;
            };
            match resolve_dimension_token_or_builtin(&key) {
                Some(val) if line_height_token_is_em(&key, val) => lh.set_percentage(val),
                Some(val) => lh.set_dp(val),
                None if from_id => lh.set_token_key(key),
                None => {}
            }
        }
        TokenValue::SurfaceMaterial(mut m) => {
            let from_id = m.has_token_id();
            let key = if from_id {
                name_of(m.token_id())
            } else if m.has_token_key() {
                m.token_key().to_str().ok().map(str::to_string)
            } else {
                None
            };
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                return;
            };
            let resolved =
                GLOBAL_TOKEN_RESOLVER.read().ok().and_then(|r| r.resolve_material_by_key(&key));
            match resolved {
                Some(mat) => m.set_material(mat),
                None if from_id => m.set_token_key(key),
                None => {}
            }
        }
    });
    themed
}

/// Eagerly resolves `DimensionValue` and `ColorValue` `token_key`s in `ls` (a node's own style)
/// into inline `dp` / `argb` values; see [`resolve_style_tokens`]. Colors that differ between
/// token themes stay `token_key`s, which [`bake_own_style`] resolves per theme.
pub fn resolve_layout_style_tokens_in_place(ls: proto::LayoutStyleMut<'_>) {
    resolve_style_tokens(ls, &[], ThemeBake::KeepThemed);
}

/// `ls` (a node's own style) as renderers get it: an owned copy with every color `token_key`
/// whose value differs between token themes baked to the active theme's value, the way shared
/// styles are ([`CoreStyleTable::materialize`]). `None` when it keeps no such color, so the
/// node's own message serves as is. The render tree calls it for every own style it resolves,
/// and again on a theme or contrast switch (`UpbNodeTree::with_restyled_slots`), so renderers
/// never resolve a color token themselves.
pub fn bake_own_style(ls: proto::LayoutStyleView<'_>) -> Option<proto::LayoutStyle> {
    if !style_has_color_token_key(ls) {
        return None;
    }
    let mut owned = ls.to_owned();
    resolve_style_tokens(owned.as_mut(), &[], ThemeBake::Theme(active_token_theme()))
        .then_some(owned)
}

/// Whether `ls` sets any `ColorValue` by `token_key`: the colors [`aether_style_kv::
/// for_each_token_value`] visits, read through a view so the common case (literal colors only)
/// copies nothing.
pub fn style_has_color_token_key(ls: proto::LayoutStyleView<'_>) -> bool {
    let key = |c: proto::ColorValueView<'_>| c.has_token_key();
    let side = |s: proto::BorderSideView<'_>| s.has_color() && key(s.color());
    if (ls.has_background_color() && key(ls.background_color()))
        || (ls.has_accent_color() && key(ls.accent_color()))
        || (ls.has_image_tint() && key(ls.image_tint()))
        || (ls.has_touch_feedback()
            && ls.touch_feedback().has_color()
            && key(ls.touch_feedback().color()))
        || (ls.has_border() && side(ls.border()))
        || (ls.has_outline() && ls.outline().has_color() && key(ls.outline().color()))
        || (ls.has_text_style() && ls.text_style().has_color() && key(ls.text_style().color()))
    {
        return true;
    }
    if ls.has_border_sides() {
        let s = ls.border_sides();
        let sides = [
            (s.has_top(), s.top()),
            (s.has_right(), s.right()),
            (s.has_bottom(), s.bottom()),
            (s.has_left(), s.left()),
            (s.has_start(), s.start()),
            (s.has_end(), s.end()),
        ];
        if sides.into_iter().any(|(has, v)| has && side(v)) {
            return true;
        }
    }
    if ls.box_shadows().iter().any(|s| s.has_color() && key(s.color())) {
        return true;
    }
    if ls.has_text_style()
        && ls.text_style().text_shadows().iter().any(|s| s.has_color() && key(s.color()))
    {
        return true;
    }
    ls.has_background_gradient()
        && ls.background_gradient().stops().iter().any(|s| s.has_color() && key(s.color()))
}

/// Eagerly resolves `LayoutStyle` `token_key`s on `node`'s own style.
pub fn resolve_node_tokens_in_place(mut node: proto::UINodeMut<'_>) {
    if node.has_layout_style() {
        resolve_layout_style_tokens_in_place(node.layout_style_mut());
    }
}
