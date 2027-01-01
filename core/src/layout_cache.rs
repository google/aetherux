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

use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Error)
)]
#[derive(Debug, Clone)]
pub enum AetherError {
    ParseError { details: String },
    DatabaseError { details: String },
    ScriptError { details: String },
    QuotaExceededError { details: String },
}

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Display for AetherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AetherError::ParseError { details } => write!(f, "Parse error: {}", details),
            AetherError::DatabaseError { details } => write!(f, "Database error: {}", details),
            AetherError::ScriptError { details } => write!(f, "Script error: {}", details),
            AetherError::QuotaExceededError { details } => {
                write!(f, "Quota exceeded error: {}", details)
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for AetherError {}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_experiment_route(
    base_route: String,
    study_id: Option<String>,
    arm: Option<String>,
) -> String {
    match (study_id.as_deref(), arm.as_deref()) {
        (Some(s), Some(a)) if !s.is_empty() && !a.is_empty() && a != "control" => {
            format!("{}__{}__{}", base_route, s, a)
        }
        _ => base_route,
    }
}

/// Canonical number → state-string conversion (ECMA-262 `Number::toString`).
///
/// Clients MUST use this when writing a `LiteralValue.double_value` (or any
/// numeric result) into the string-keyed state store, instead of the platform
/// `toString` (`String(Double)` on Swift, `Double.toString()` / `toLong()` on
/// Kotlin). CEL `value_expr` results, Boa script results, the web renderer and
/// Rust ingest (`entity_arena::literal_value_to_string`) all already produce
/// this form, so a mismatch here silently breaks string equality in
/// conditions and `<items>.length` parsing in repeaters. Examples:
/// `3.0 → "3"`, `-0.0 → "0"`, `0.5 → "0.5"`, `1e21 → "1e+21"`,
/// `1e-7 → "1e-7"`, `NaN → "NaN"`, `∞ → "Infinity"`.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_js_number_to_string(n: f64) -> String {
    ast_evaluator::js_number_to_string(n)
}

/// Which JSON envelope `aether_json_state_updates` is reading. The variants
/// differ only in what the top level means; see `entity_arena` for each mapping.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonStateEnvelope {
    /// A server-action response body: `state_delta` / `stateDelta` when
    /// present, otherwise the whole object is the state map
    /// (`entity_arena::json_response_state_updates`).
    ServerResponse,
    /// A `/_aether/api/v1/subscribe` event payload: only `state_delta` /
    /// `patch` / `operations` arrays and a `dynamic_state` object carry state;
    /// the envelope itself never does (`entity_arena::push_message_state_updates`).
    PushMessage,
    /// A bare JSON object merged key by key with no envelope at all, such as an
    /// `optimistic_state` expression that evaluated to a map
    /// (`entity_arena::flat_object_state_updates`).
    FlatObject,
}

/// The flat state writes named by a JSON `body` in the given `envelope`, in
/// document order, as `(key, value)` pairs the store can hold.
///
/// This is the one implementation of the wire-to-state mapping the mobile
/// clients use for JSON: Swift calls it through uniffi, Kotlin through
/// `nativeJsonStateUpdates` in `jni_bridge.rs`. Neither applies anything
/// here; each caller pushes the pairs through its own route-trust gate. Fails
/// with `ParseError` when `body` is not JSON of the shape the envelope
/// accepts, so a caller can tell a malformed payload from one with no state.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_json_state_updates(
    body: String,
    envelope: JsonStateEnvelope,
) -> Result<Vec<StateChange>, AetherError> {
    let updates = match envelope {
        JsonStateEnvelope::ServerResponse => entity_arena::json_response_state_updates(&body),
        JsonStateEnvelope::PushMessage => entity_arena::push_message_state_updates(&body),
        JsonStateEnvelope::FlatObject => entity_arena::flat_object_state_updates(&body),
    }
    .map_err(|details| AetherError::ParseError { details })?;
    Ok(updates.into_iter().map(|(key, value)| StateChange { key, value }).collect())
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn apply_serialized_layout(
    bytes: Vec<u8>,
    viewport_state: std::sync::Arc<AetherHostState>,
    state_store: std::sync::Arc<StateStore>,
) -> Result<(), AetherError> {
    let mut clean_bytes = bytes;

    // Validate and strip trailing dev version metadata to prevent UPB parsing errors
    let (payload_len, build_id) = {
        let (payload, build_id) = upb_node_tree::split_dev_marker(&clean_bytes);
        (payload.len(), build_id.map(|id| id.to_vec()))
    };
    if let Some(build_id) = build_id {
        #[cfg(all(debug_assertions, not(test)))]
        {
            if std::env::var("AETHER_BYPASS_VERSION_CHECK").is_err() {
                let layout_build_id = std::str::from_utf8(&build_id).unwrap_or("");
                if layout_build_id != aether_build_version::WORKSPACE_BUILD_ID {
                    return Err(AetherError::ParseError {
                        details: format!(
                            "Aether Workspace Build Mismatch!\n\
                            --------------------------------------------------\n\
                            The layout schema has changed or host binary was rebuilt.\n\
                            Server Layout Build ID: {}\n\
                            Client JNI Library Build ID: {}\n\
                            \n\
                            How to resolve this:\n\
                            1. If using a split Cloudtop+Mac setup, run: \n\
                            'bin/aether pull' on your client machine.\n\
                            2. If running locally (OSS / single machine), rebuild the app:\n\
                            './gradlew clean assembleDebug'\n\
                            --------------------------------------------------",
                            layout_build_id,
                            aether_build_version::WORKSPACE_BUILD_ID
                        ),
                    });
                }
            }
        }
        #[cfg(not(all(debug_assertions, not(test))))]
        let _ = build_id;
        // Strip trailing 36 bytes
        clean_bytes.truncate(payload_len);
    }

    let cache = viewport_state.layout_cache.lock_recover().clone();

    {
        let mut slot = viewport_state.state_store.lock_recover();
        *slot = Some(state_store.clone());
    }

    upb_parser::apply_serialized_layout(
        &clean_bytes,
        &viewport_state,
        state_store.clone(),
        cache.as_deref(),
    )
    .map(|_title| ())
    .map_err(|e| AetherError::ParseError { details: e.to_string() })
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageWriteMode {
    WriteThrough,
    WriteBack,
}

#[derive(Debug, Clone)]
struct CacheEntry {
    value: String,
    expires_at: Option<i64>,
}

// Thread-safe layout cache persistence coordinator backed by a platform storage provider
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
#[derive(Debug)]
pub struct LayoutCache {
    storage_provider: std::sync::Mutex<Option<std::sync::Arc<dyn AetherStorageProvider>>>,
    max_global_size: std::sync::Mutex<usize>,
    max_namespace_size: std::sync::Mutex<usize>,
    mem_cache: std::sync::RwLock<std::collections::HashMap<String, CacheEntry>>,
    mem_usage: std::sync::Mutex<MemCacheUsage>,
}

impl Default for LayoutCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl LayoutCache {
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi::constructor
    )]
    pub fn new() -> Self {
        Self {
            storage_provider: std::sync::Mutex::new(None),
            max_global_size: std::sync::Mutex::new(50 * 1024 * 1024), // Default 50 MB
            max_namespace_size: std::sync::Mutex::new(5 * 1024 * 1024), // Default 5 MB
            mem_cache: std::sync::RwLock::new(std::collections::HashMap::new()),
            mem_usage: std::sync::Mutex::new(MemCacheUsage::default()),
        }
    }

    pub fn initialize(
        &self,
        storage_provider: Box<dyn AetherStorageProvider>,
        max_global_bytes: Option<i64>,
        max_namespace_bytes: Option<i64>,
        write_mode: Option<StorageWriteMode>,
    ) -> Result<(), AetherError> {
        self.initialize_internal(
            std::sync::Arc::from(storage_provider),
            max_global_bytes,
            max_namespace_bytes,
            write_mode,
        )
    }
}

/// Namespace holding the FNV-1a 64 fingerprint of every `js_bundles_content`
/// entry, written by `register_js_bundle` and checked on every read.
const JS_BUNDLE_FINGERPRINT_NAMESPACE: &str = "js_bundles_fnv";

/// Hex fingerprint of `bytes` as stored in `js_bundles_fnv`.
pub(crate) fn content_fingerprint(bytes: &[u8]) -> String {
    format!("{:016x}", upb_node_tree::fnv1a_64(bytes))
}

/// Byte accounting for `mem_cache`, kept incrementally so quota checks do not
/// rescan the map on every write.
#[derive(Debug, Default)]
struct MemCacheUsage {
    total_bytes: usize,
    namespace_bytes: std::collections::HashMap<String, usize>,
}

impl LayoutCache {
    /// Attaches the host storage provider and applies the size quotas.
    ///
    /// `write_mode` is accepted only so the uniffi signature the Kotlin and
    /// Swift shells already call stays unchanged; writes always go straight
    /// through the provider, which owns durability on each platform.
    pub fn initialize_internal(
        &self,
        storage_provider: std::sync::Arc<dyn AetherStorageProvider>,
        max_global_bytes: Option<i64>,
        max_namespace_bytes: Option<i64>,
        _write_mode: Option<StorageWriteMode>,
    ) -> Result<(), AetherError> {
        *self.storage_provider.lock_recover() = Some(storage_provider);

        if let Some(global_bytes) = max_global_bytes {
            *self.max_global_size.lock_recover() = global_bytes.max(0) as usize;
        }

        if let Some(namespace_bytes) = max_namespace_bytes {
            *self.max_namespace_size.lock_recover() = namespace_bytes.max(0) as usize;
        }

        // Clear local memory cache on re-initialization
        self.mem_cache.write_recover().clear();
        *self.mem_usage.lock_recover() = MemCacheUsage::default();

        Ok(())
    }

    /// A clone of the storage provider handle. The mutex is released before
    /// this returns, so provider calls never run under it.
    pub(crate) fn provider(&self) -> Option<std::sync::Arc<dyn AetherStorageProvider>> {
        self.storage_provider.lock_recover().clone()
    }

    pub(crate) fn require_provider(
        &self,
    ) -> Result<std::sync::Arc<dyn AetherStorageProvider>, AetherError> {
        self.provider().ok_or_else(|| AetherError::DatabaseError {
            details: "Storage provider not initialized".to_string(),
        })
    }

    /// Writes a layout payload under its LFH key.
    pub(crate) fn store_layout_bytes(
        provider: &dyn AetherStorageProvider,
        hash: &str,
        bytes: &[u8],
        what: &str,
    ) -> Result<(), AetherError> {
        provider.set_item("layouts".to_string(), hash.to_string(), bytes.to_vec(), -1).map_err(
            |e| AetherError::DatabaseError { details: format!("Failed to write {}: {}", what, e) },
        )
    }

    // Legacy save_layout, load_layout, get_cached_uris, and clear_cache have been removed.

    /// Loads a cached layout by its LFH key.
    pub fn load_layout_by_hash(&self, hash_key: String) -> Option<Vec<u8>> {
        let provider = self.provider()?;
        provider.get_item("layouts".to_string(), hash_key).ok().flatten()
    }

    pub fn resolve_asset(&self, asset_id: String) -> Option<String> {
        let provider = self.provider()?;
        let bytes = provider.get_item("assets".to_string(), asset_id.clone()).ok().flatten()?;
        String::from_utf8(bytes).ok()
    }

    /// Records where an asset lives on local disk.
    ///
    /// `hash` is accepted for signature compatibility with the shells but is
    /// not stored: assets are looked up by id and the host verifies content
    /// when it downloads them.
    pub fn register_asset(
        &self,
        asset_id: String,
        local_path: String,
        _hash: String,
    ) -> Result<(), AetherError> {
        let provider = self.require_provider()?;
        provider
            .set_item("assets".to_string(), asset_id.clone(), local_path.as_bytes().to_vec(), -1)
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to register asset: {}", e),
            })?;
        Ok(())
    }

    pub fn clear_assets(&self) -> Result<(), AetherError> {
        let provider = self.require_provider()?;
        provider.clear_namespace("assets".to_string()).map_err(|e| AetherError::DatabaseError {
            details: format!("Failed to clear assets: {}", e),
        })?;
        Ok(())
    }

    pub fn get_cached_js_hash(&self, package_name: String) -> Option<String> {
        let provider = self.provider()?;
        let bytes = provider
            .get_item("js_bundles_hash".to_string(), package_name.clone())
            .ok()
            .flatten()?;
        String::from_utf8(bytes).ok()
    }

    pub fn register_js_bundle(
        &self,
        package_name: String,
        hash: String,
        content: String,
    ) -> Result<(), AetherError> {
        let provider = self.require_provider()?;
        provider
            .set_item(
                "js_bundles_hash".to_string(),
                package_name.clone(),
                hash.as_bytes().to_vec(),
                -1,
            )
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to register JS bundle hash: {}", e),
            })?;
        provider
            .set_item(
                JS_BUNDLE_FINGERPRINT_NAMESPACE.to_string(),
                package_name.clone(),
                content_fingerprint(content.as_bytes()).into_bytes(),
                -1,
            )
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to register JS bundle fingerprint: {}", e),
            })?;
        provider
            .set_item(
                "js_bundles_content".to_string(),
                package_name.clone(),
                content.as_bytes().to_vec(),
                -1,
            )
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to register JS bundle content: {}", e),
            })?;
        Ok(())
    }

    /// Reads a registered JS bundle back, refusing content whose fingerprint
    /// no longer matches the one written by `register_js_bundle`.
    pub(crate) fn load_verified_js_bundle(
        &self,
        package_name: &str,
    ) -> Result<String, AetherError> {
        let provider = self.require_provider()?;
        let bytes = provider
            .get_item("js_bundles_content".to_string(), package_name.to_string())
            .map_err(|e| AetherError::DatabaseError { details: e.to_string() })?
            .ok_or_else(|| AetherError::ScriptError {
                details: format!("Package {} not found in cache", package_name),
            })?;
        let sidecar = provider
            .get_item(JS_BUNDLE_FINGERPRINT_NAMESPACE.to_string(), package_name.to_string())
            .ok()
            .flatten();
        if sidecar.as_deref() != Some(content_fingerprint(&bytes).as_bytes()) {
            return Err(AetherError::ScriptError {
                details: format!("Package {} failed integrity verification", package_name),
            });
        }
        String::from_utf8(bytes).map_err(|e| AetherError::ParseError {
            details: format!("Failed to parse JS bundle content: {:?}", e),
        })
    }

    // --- Developer Namespaced Persistence storage methods ---

    fn now_secs() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    pub fn db_set_item(
        &self,
        namespace_id: String,
        key: String,
        value: String,
        ttl_secs: Option<i64>,
    ) -> Result<(), AetherError> {
        let now = Self::now_secs();
        // A TTL is a positive duration bounded by the policy ceiling; anything
        // else (zero, negative, absurdly large) is treated as "no expiry" so a
        // hostile value cannot underflow the expiry arithmetic below.
        let ttl_secs =
            ttl_secs.filter(|ttl| *ttl > 0).map(|ttl| ttl.min(constants::SECURITY_MAX_TTL_SECS));
        let expires_at = ttl_secs.map(|ttl| now.saturating_add(ttl));

        let entry_bytes = key.len() + value.len();
        let cache_key = format!("{}:{}", namespace_id, key);

        // 1. Quota check against the incrementally maintained totals.
        let limit_namespace = *self.max_namespace_size.lock_recover();
        let limit_global = *self.max_global_size.lock_recover();
        {
            let cache = self.mem_cache.read_recover();
            let usage = self.mem_usage.lock_recover();
            let old_size = cache.get(&cache_key).map(|e| key.len() + e.value.len()).unwrap_or(0);
            let ns_size = usage.namespace_bytes.get(&namespace_id).copied().unwrap_or(0);
            let ns_after = ns_size.saturating_sub(old_size).saturating_add(entry_bytes);
            if ns_after > limit_namespace {
                return Err(AetherError::QuotaExceededError {
                    details: format!(
                        "Namespace quota exceeded: Limit {} MB, current + payload is {} bytes",
                        limit_namespace / (1024 * 1024),
                        ns_after
                    ),
                });
            }
            let glob_after = usage.total_bytes.saturating_sub(old_size).saturating_add(entry_bytes);
            if glob_after > limit_global {
                return Err(AetherError::QuotaExceededError {
                    details: format!(
                        "Global storage quota exceeded: Limit {} MB, current + payload is {} bytes",
                        limit_global / (1024 * 1024),
                        glob_after
                    ),
                });
            }
        }

        // 2. Perform the write to platform storage without holding any lock.
        let provider = self.require_provider()?;
        let ttl = ttl_secs.map(|t| t.min(i32::MAX as i64) as i32).unwrap_or(-1);
        provider
            .set_item(namespace_id.clone(), key.clone(), value.as_bytes().to_vec(), ttl)
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to write to platform storage: {}", e),
            })?;

        // 3. Publish to the memory cache and adjust the running totals.
        let mut cache = self.mem_cache.write_recover();
        let previous = cache.insert(cache_key, CacheEntry { value, expires_at });
        let old_size = previous.map(|e| key.len() + e.value.len()).unwrap_or(0);
        let mut usage = self.mem_usage.lock_recover();
        usage.total_bytes = usage.total_bytes.saturating_sub(old_size).saturating_add(entry_bytes);
        let ns = usage.namespace_bytes.entry(namespace_id).or_insert(0);
        *ns = ns.saturating_sub(old_size).saturating_add(entry_bytes);
        Ok(())
    }

    pub fn db_get_item(&self, namespace_id: String, key: String) -> Option<String> {
        let now = Self::now_secs();
        let cache_key = format!("{}:{}", namespace_id, key);

        // 1. Check Memory Cache
        {
            let cache = self.mem_cache.read_recover();
            if let Some(entry) = cache.get(&cache_key) {
                if let Some(exp) = entry.expires_at {
                    if now > exp {
                        drop(cache);
                        let _ = self.db_remove_item(namespace_id, key);
                        return None;
                    }
                }
                return Some(entry.value.clone());
            }
        }

        // 2. Cache Miss: Lazy Load from Platform Storage
        let provider = self.provider()?;
        let bytes = provider.get_item(namespace_id.clone(), key.clone()).ok().flatten()?;
        let val = String::from_utf8(bytes).ok()?;
        self.insert_into_mem_cache(&namespace_id, &key, val.clone(), None);
        Some(val)
    }

    /// Inserts without quota enforcement (used for values that already live in
    /// platform storage) while keeping the running totals correct.
    fn insert_into_mem_cache(
        &self,
        namespace_id: &str,
        key: &str,
        value: String,
        expires_at: Option<i64>,
    ) {
        let cache_key = format!("{}:{}", namespace_id, key);
        let entry_bytes = key.len() + value.len();
        let mut cache = self.mem_cache.write_recover();
        let previous = cache.insert(cache_key, CacheEntry { value, expires_at });
        let old_size = previous.map(|e| key.len() + e.value.len()).unwrap_or(0);
        let mut usage = self.mem_usage.lock_recover();
        usage.total_bytes = usage.total_bytes.saturating_sub(old_size).saturating_add(entry_bytes);
        let ns = usage.namespace_bytes.entry(namespace_id.to_string()).or_insert(0);
        *ns = ns.saturating_sub(old_size).saturating_add(entry_bytes);
    }

    /// Removes one entry from the memory cache and its byte accounting.
    fn evict_from_mem_cache(&self, namespace_id: &str, key: &str) {
        let cache_key = format!("{}:{}", namespace_id, key);
        let mut cache = self.mem_cache.write_recover();
        if let Some(previous) = cache.remove(&cache_key) {
            let old_size = key.len() + previous.value.len();
            let mut usage = self.mem_usage.lock_recover();
            usage.total_bytes = usage.total_bytes.saturating_sub(old_size);
            if let Some(ns) = usage.namespace_bytes.get_mut(namespace_id) {
                *ns = ns.saturating_sub(old_size);
            }
        }
    }

    pub fn db_remove_item(&self, namespace_id: String, key: String) -> Result<(), AetherError> {
        self.evict_from_mem_cache(&namespace_id, &key);

        let provider = self.require_provider()?;
        provider.remove_item(namespace_id.clone(), key.clone()).map_err(|e| {
            AetherError::DatabaseError { details: format!("Failed to remove item: {}", e) }
        })?;

        Ok(())
    }

    pub fn db_prune_expired(&self) -> Result<(), AetherError> {
        let now = Self::now_secs();

        // Collect under the read lock, then release it: `db_remove_item`
        // takes the write lock itself.
        let expired: Vec<(String, String)> = {
            let cache = self.mem_cache.read_recover();
            cache
                .iter()
                .filter(|(_, e)| e.expires_at.map(|exp| now > exp).unwrap_or(false))
                .filter_map(|(k, _)| {
                    k.split_once(':').map(|(ns, key)| (ns.to_string(), key.to_string()))
                })
                .collect()
        };

        for (namespace, key) in expired {
            let _ = self.db_remove_item(namespace, key);
        }

        Ok(())
    }
}

// =============================================================================
// Eager Pre-fetching & Background Derivation FFI Infrastructure
// =============================================================================
use std::sync::OnceLock;

pub fn global_pre_derived_cache() -> &'static PreDerivedLayoutCache {
    static CACHE: OnceLock<PreDerivedLayoutCache> = OnceLock::new();
    CACHE.get_or_init(|| PreDerivedLayoutCache::new(3))
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct AetherMemoryStats {
    pub active_upb_tree_bytes: u64,
    pub pre_derived_cache_bytes: u64,
    pub pre_derived_cache_entries: u32,
    pub entity_arena_bytes: u64,
    pub entity_arena_count: u32,
    pub boa_vm_resident: bool,
    pub boa_invocations_total: u64,
    pub trim_events_total: u64,
    pub eviction_count: u64,
    pub budget_exceeded_count: u64,
}

/// Slot indices for the `long[]` written by `Java_..._nativeGetMemoryStats`.
pub mod memory_stats_index {
    pub const ACTIVE_UPB_TREE_BYTES: usize = 0;
    pub const PRE_DERIVED_CACHE_BYTES: usize = 1;
    pub const PRE_DERIVED_CACHE_ENTRIES: usize = 2;
    pub const ENTITY_ARENA_BYTES: usize = 3;
    pub const ENTITY_ARENA_COUNT: usize = 4;
    pub const BOA_VM_RESIDENT: usize = 5;
    pub const BOA_INVOCATIONS_TOTAL: usize = 6;
    pub const TRIM_EVENTS_TOTAL: usize = 7;
    pub const EVICTION_COUNT: usize = 8;
    pub const BUDGET_EXCEEDED_COUNT: usize = 9;
}

/// Number of slots in the packed `long[]`: every field of [`AetherMemoryStats`].
pub const MEMORY_STATS_FIELD_COUNT: usize = 10;

impl AetherMemoryStats {
    /// Flattens the snapshot into the packed `long[]` layout.
    pub fn to_packed(&self) -> [i64; MEMORY_STATS_FIELD_COUNT] {
        let mut packed = [0i64; MEMORY_STATS_FIELD_COUNT];
        packed[memory_stats_index::ACTIVE_UPB_TREE_BYTES] = self.active_upb_tree_bytes as i64;
        packed[memory_stats_index::PRE_DERIVED_CACHE_BYTES] = self.pre_derived_cache_bytes as i64;
        packed[memory_stats_index::PRE_DERIVED_CACHE_ENTRIES] =
            self.pre_derived_cache_entries as i64;
        packed[memory_stats_index::ENTITY_ARENA_BYTES] = self.entity_arena_bytes as i64;
        packed[memory_stats_index::ENTITY_ARENA_COUNT] = self.entity_arena_count as i64;
        packed[memory_stats_index::BOA_VM_RESIDENT] = i64::from(self.boa_vm_resident);
        packed[memory_stats_index::BOA_INVOCATIONS_TOTAL] = self.boa_invocations_total as i64;
        packed[memory_stats_index::TRIM_EVENTS_TOTAL] = self.trim_events_total as i64;
        packed[memory_stats_index::EVICTION_COUNT] = self.eviction_count as i64;
        packed[memory_stats_index::BUDGET_EXCEEDED_COUNT] = self.budget_exceeded_count as i64;
        packed
    }
}

/// Collects a snapshot packed for a caller-owned buffer of `out_capacity`
/// elements, or `None` when that buffer is too small to hold one.
pub fn packed_memory_stats(out_capacity: i64) -> Option<[i64; MEMORY_STATS_FIELD_COUNT]> {
    if out_capacity < MEMORY_STATS_FIELD_COUNT as i64 {
        return None;
    }
    Some(collect_memory_stats().to_packed())
}

static TRIM_EVENTS_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Returns freed native heap pages back to the OS kernel immediately.
/// - Android (Bionic Scudo): `mallopt(M_PURGE = -101, 0)` issues `MADV_DONTNEED`.
/// - iOS / macOS (`libmalloc`): `malloc_zone_pressure_relief(nullptr, 0)` reclaims
///   `MADV_FREE_REUSABLE` pages so iOS Jetsam `phys_footprint` drops immediately.
pub fn release_freed_pages_to_os() {
    #[cfg(target_os = "android")]
    unsafe {
        extern "C" {
            fn dlsym(
                handle: *mut core::ffi::c_void,
                symbol: *const core::ffi::c_char,
            ) -> *mut core::ffi::c_void;
        }
        let sym = dlsym(core::ptr::null_mut(), b"mallopt\0".as_ptr() as *const core::ffi::c_char);
        if !sym.is_null() {
            let mallopt_fn: extern "C" fn(i32, i32) -> i32 = core::mem::transmute(sym);
            let _ = mallopt_fn(-101, 0);
        }
    }
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    unsafe {
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        let _ = malloc_zone_pressure_relief(core::ptr::null_mut(), 0);
    }
}

/// Cooperative 3-tier memory pressure handler invoked by Android `onTrimMemory` and iOS
/// `didReceiveMemoryWarningNotification` / `didEnterBackgroundNotification`.
#[no_mangle]
pub extern "C" fn aether_core_trim_memory(level: u32) {
    TRIM_EVENTS_TOTAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match level {
        1 => {
            // Level 1 (Light / TRIM_MEMORY_RUNNING_LOW): flush regex-lite NFA cache & trigger GC
            crate::ast_evaluator::clear_regex_cache();
            crate::boa_runtime::BoaRuntime::request_gc();
        }
        2 => {
            // Level 2 (Moderate / App backgrounded): clear layout cache, prune unpinned entities,
            // shut down Boa VM thread, and purge freed allocator pages to the kernel.
            crate::ast_evaluator::clear_regex_cache();
            crate::upb_parser::clear_template_archetype_cache();
            global_pre_derived_cache().clear();
            if let Ok(mut arena) = crate::entity_arena::GLOBAL_ENTITY_ARENA.write() {
                arena.evict_unpinned_entities();
            }
            crate::entity_arena::for_each_private_arena(|arena| arena.evict_unpinned_entities());
            crate::boa_runtime::BoaRuntime::shutdown_vm_thread();
            release_freed_pages_to_os();
        }
        3 => {
            // Level 3 (Critical / Imminent OOM / Jetsam warning): purge all unpinned entities,
            // rollback frames, layout caches, Boa VM thread, and return pages to the kernel.
            crate::ast_evaluator::clear_regex_cache();
            crate::upb_parser::clear_template_archetype_cache();
            global_pre_derived_cache().clear();
            if let Ok(mut arena) = crate::entity_arena::GLOBAL_ENTITY_ARENA.write() {
                arena.clear_all_unpinned_and_rollback_stack();
            }
            crate::entity_arena::for_each_private_arena(|arena| {
                arena.clear_all_unpinned_and_rollback_stack()
            });
            crate::boa_runtime::BoaRuntime::shutdown_vm_thread();
            release_freed_pages_to_os();
        }
        _ => {}
    }
}

pub fn collect_memory_stats() -> AetherMemoryStats {
    let cache = global_pre_derived_cache();
    let (mut entity_bytes, mut entity_count, mut entity_evictions) =
        if let Ok(arena) = crate::entity_arena::GLOBAL_ENTITY_ARENA.read() {
            (arena.estimated_bytes() as u64, arena.entity_count() as u32, arena.eviction_count())
        } else {
            (0, 0, 0)
        };
    // Sessions' and guests' arenas count too.
    crate::entity_arena::for_each_private_arena(|arena| {
        entity_bytes += arena.estimated_bytes() as u64;
        entity_count += arena.entity_count() as u32;
        entity_evictions += arena.eviction_count();
    });
    AetherMemoryStats {
        active_upb_tree_bytes: crate::upb_node_tree::ACTIVE_UPB_TREE_BYTES
            .load(std::sync::atomic::Ordering::Relaxed),
        pre_derived_cache_bytes: cache.current_bytes() as u64,
        pre_derived_cache_entries: cache.entry_count() as u32,
        entity_arena_bytes: entity_bytes,
        entity_arena_count: entity_count,
        boa_vm_resident: crate::boa_runtime::BoaRuntime::is_vm_resident(),
        boa_invocations_total: crate::boa_runtime::BoaRuntime::invocations_total(),
        trim_events_total: TRIM_EVENTS_TOTAL.load(std::sync::atomic::Ordering::Relaxed),
        eviction_count: cache.eviction_count() + entity_evictions,
        budget_exceeded_count: crate::upb_node_tree::LAYOUT_BUDGET_EXCEEDED_COUNT
            .load(std::sync::atomic::Ordering::Relaxed),
    }
}

#[no_mangle]
pub unsafe extern "C" fn aether_get_memory_stats(out: *mut AetherMemoryStats) {
    if !out.is_null() {
        *out = collect_memory_stats();
    }
}

#[no_mangle]
pub extern "C" fn aether_set_scripting_enabled(enabled: bool) {
    crate::boa_runtime::BoaRuntime::set_scripting_enabled(enabled);
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn load_pre_derived_layout(
    viewport_state: std::sync::Arc<AetherHostState>,
    path: String,
) -> Result<bool, AetherError> {
    if let Some(pre_derived) = global_pre_derived_cache().get(&path) {
        let _serialized = viewport_state.tree_edit_lock.lock_recover();
        viewport_state.forget_all_nodes();
        let snap = &pre_derived.viewport_state;
        *viewport_state.root_node_id.lock_recover() = Some(pre_derived.root_node_id);
        *viewport_state.title.lock_recover() = snap.title.clone();
        viewport_state.set_script_module(snap.script_module.clone());
        if let Some(store) = viewport_state.state_store.lock_recover().as_ref() {
            store.forget_evaluated_module();
        }
        *viewport_state.active_theme.lock_recover() = snap.active_theme.clone();
        viewport_state.resource_manager.replace_specs(snap.resources.clone());
        *viewport_state.node_template_styles.lock_recover() = snap.node_template_styles.clone();
        *viewport_state.reactive_ast_bindings.lock_recover() = snap.reactive_ast_bindings.clone();
        *viewport_state.reactive_repeater_bindings.lock_recover() =
            upb_parser::clone_repeater_bindings_with_fresh_windows(
                &snap.reactive_repeater_bindings,
            );
        *viewport_state.node_reactive_keys.lock_recover() = snap.node_reactive_keys.clone();
        *viewport_state.node_repeater_keys.lock_recover() = snap.node_repeater_keys.clone();
        *viewport_state.last_evaluated_values.lock_recover() = snap.last_evaluated_values.clone();
        {
            let mut ss_slot = viewport_state.state_store.lock_recover();
            if ss_slot.is_none() {
                *ss_slot = snap.state_store.as_ref().and_then(|w| w.upgrade());
            }
            if let Some(ref ss) = *ss_slot {
                ss.clear_resource_specs();
                for spec in snap.resources.values() {
                    ss.register_resource_spec(spec.clone());
                }
                ss.clear_derived_bindings();
                for db in &snap.derived_bindings {
                    ss.register_derived_binding(db.clone());
                }
                if !snap.derived_bindings.is_empty() {
                    ss.refresh_derived_bindings();
                    let _ = ss.take_dirty_derived_keys();
                }
                ss.watch_replayed_paths(snap.reactive_ast_bindings.keys());
            }
        }
        {
            let mut lc_slot = viewport_state.layout_cache.lock_recover();
            if lc_slot.is_none() {
                *lc_slot = snap.layout_cache.as_ref().and_then(|w| w.upgrade());
            }
        }
        let context = viewport_state.root_text_context.lock_recover().clone();
        let tree = match context {
            Some(context) => {
                std::sync::Arc::new(pre_derived.tree.with_root_text_context(Some(context)).0)
            }
            None => pre_derived.tree,
        };
        viewport_state.render_tree.store(Some(tree));
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn pre_derive_layout(
    target_path: String,
    template_id: String,
    data_payload: Vec<u8>,
    state_store: std::sync::Arc<StateStore>,
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Result<(), AetherError> {
    // 1. Load the pre-compiled template from the storage provider!
    let layout_bytes = aetherux_client_load_layout(template_id.clone(), layout_cache.clone())
        .ok_or_else(|| AetherError::ParseError {
            details: format!("Route {} not found in active registry cache", template_id),
        })?;

    // 2. Write the route's dynamic state values into a DETACHED fork of the
    // state store.
    let scratch_state = std::sync::Arc::new(state_store.fork_detached());
    if let Ok(delta) = ProtoStateDelta::parse(&data_payload) {
        for op in delta.operations() {
            if op.has_value() {
                let val = op.value();
                let path = op.path();
                let sp = op.state_path();
                let key = if !sp.is_empty() {
                    sp.to_str().unwrap_or_default().trim_start_matches('/')
                } else if !path.is_empty() {
                    path.to_str()
                        .unwrap_or_default()
                        .trim_start_matches("state.")
                        .trim_start_matches('/')
                } else {
                    ""
                };
                if !key.is_empty() {
                    let val_str = val.string_value().to_str().unwrap_or_default();
                    scratch_state.set_state(key.to_string(), val_str.to_string());
                }
            }
        }
    }

    // 3. Evaluate the template using the UPB parser to resolve the UPB arena tree
    let dummy_viewport = std::sync::Arc::new(AetherHostState::new());
    upb_parser::apply_serialized_layout(
        &layout_bytes,
        &dummy_viewport,
        scratch_state.clone(),
        Some(&layout_cache),
    )
    .map_err(|e| AetherError::ParseError { details: e.to_string() })?;

    // 4. Save the resolved UPB arena tree and reactive viewport state in the pre-derived cache!
    let tree = dummy_viewport.render_tree.load().as_ref().cloned().ok_or_else(|| {
        AetherError::ParseError { details: "Parsed layout has no render tree".to_string() }
    })?;
    let root_node_id = dummy_viewport.root_node_id.lock_recover().clone().ok_or_else(|| {
        AetherError::ParseError { details: "Parsed layout has no root node ID".to_string() }
    })?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    dummy_viewport.ensure_archetype_maps_materialized();
    let viewport_snapshot =
        std::sync::Arc::new(crate::pre_derived_cache::PreDerivedViewportState {
            title: std::mem::take(&mut *dummy_viewport.title.lock_recover()),
            script_module: std::mem::take(&mut *dummy_viewport.script_module.lock_recover()),
            active_theme: std::mem::take(&mut *dummy_viewport.active_theme.lock_recover()),
            resources: dummy_viewport.resource_manager.take_specs(),
            derived_bindings: scratch_state.derived_binding_specs(),
            node_template_styles: std::mem::take(
                &mut *dummy_viewport.node_template_styles.lock_recover(),
            ),
            reactive_ast_bindings: std::mem::take(
                &mut *dummy_viewport.reactive_ast_bindings.lock_recover(),
            ),
            reactive_repeater_bindings: std::mem::take(
                &mut *dummy_viewport.reactive_repeater_bindings.lock_recover(),
            ),
            node_reactive_keys: std::mem::take(
                &mut *dummy_viewport.node_reactive_keys.lock_recover(),
            ),
            node_repeater_keys: std::mem::take(
                &mut *dummy_viewport.node_repeater_keys.lock_recover(),
            ),
            last_evaluated_values: std::mem::take(
                &mut *dummy_viewport.last_evaluated_values.lock_recover(),
            ),
            state_store: Some(std::sync::Arc::downgrade(&state_store)),
            layout_cache: Some(std::sync::Arc::downgrade(&layout_cache)),
        });

    let pre_derived = PreDerivedLayout {
        path: target_path.clone(),
        root_node_id,
        tree,
        derived_timestamp: now,
        viewport_state: viewport_snapshot,
    };

    global_pre_derived_cache().insert(target_path, pre_derived);
    Ok(())
}

// Legacy process_sync_response and commit_prefetch_templates have been removed.

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait PlatformNetworkDelegate: Send + Sync {
    fn fetch_url(&self, url: String, headers: HashMap<String, String>) -> NetworkResponse;
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait AetherUXViewportListener: Send + Sync {
    fn on_load_start(&self);
    fn on_load_success(&self, is_stale: bool);
    fn on_load_error(&self, error_code: i32, message: String);
    fn on_content_ready(&self);
    fn on_scroll(&self, scroll_x: i32, scroll_y: i32, is_dragging: bool);
    fn on_action_triggered(&self, action_id: String, params: HashMap<String, String>);
}

/// `scheme://host[:port]` of `url_str`; empty for a relative URL.
fn url_origin(url_str: &str) -> &str {
    let Some(scheme_end) = url_str.find("://") else {
        return "";
    };
    let rest = &url_str[scheme_end + 3..];
    let host_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &url_str[..scheme_end + 3 + host_len]
}

fn extract_route_from_url(url_str: &str) -> String {
    if let Some(path_start) = url_str.find("://") {
        let rest = &url_str[path_start + 3..];
        if let Some(path_idx) = rest.find('/') {
            let path_and_query = &rest[path_idx..];
            if let Some(query_idx) = path_and_query.find('?') {
                return path_and_query[..query_idx].to_string();
            } else {
                return path_and_query.to_string();
            }
        }
    }
    if url_str.starts_with('/') {
        if let Some(query_idx) = url_str.find('?') {
            return url_str[..query_idx].to_string();
        } else {
            return url_str.to_string();
        }
    }
    "/".to_string()
}

fn header_value_ignore_ascii_case<'a>(
    headers: &'a HashMap<String, String>,
    name: &str,
) -> Option<&'a str> {
    headers.get(name).map(String::as_str).or_else(|| {
        headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .min_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, v)| v.as_str())
    })
}

fn parse_cache_control_max_age(header: &str) -> Option<i64> {
    for directive in header.split(',') {
        let trimmed = directive.trim();
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim().eq_ignore_ascii_case("max-age") {
                let raw = val.trim();
                let unquoted =
                    raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(raw);
                if !unquoted.is_empty() && unquoted.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(secs) = unquoted.parse::<i64>() {
                        return Some(secs);
                    }
                }
            }
        }
    }
    None
}

/// The JNI/FFI-compatible entry point that orchestrates the entire Stale-While-Revalidate
/// page loading and caching lifecycle asynchronously on a background thread.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_viewport_load_page(
    viewport: std::sync::Arc<AetherHostState>,
    request_url: String,
    client_id: String,
    extra_headers: Option<HashMap<String, String>>, // Accepts dynamic per-request UI headers!
    delegate: Box<dyn PlatformNetworkDelegate>,
    listener: Box<dyn AetherUXViewportListener>,
) {
    // Spawn a background thread to prevent blocking the UI main thread during cache and network
    // operations
    let listener: std::sync::Arc<dyn AetherUXViewportListener> = std::sync::Arc::from(listener);
    let listener_for_spawn_failure = listener.clone();
    let spawned =
        std::thread::Builder::new().name("aether-load-page".to_string()).spawn(move || {
            // 1. Trigger Load Start Notification
            listener.on_load_start();

            // 2. Resolve Cache Client
            let cache_opt = viewport.layout_cache.lock_recover().clone();

            let cache = match cache_opt {
                Some(c) => c,
                None => {
                    listener.on_load_error(-1, "Viewport layout cache not initialized".to_string());
                    return;
                }
            };

            // 3. Query the SWR Page Data Cache
            let cached_data_opt = cache.load_page_data(request_url.clone());
            let mut data_hash_val = String::new();
            let mut has_stale_render = false;

            if let Some(cached_data) = &cached_data_opt {
                data_hash_val = cached_data.data_hash.clone();

                // Trigger Load Success immediately to render the stale cached content (0ms
                // transition!)
                listener.on_load_success(cached_data.is_stale);
                has_stale_render = true;

                // If the cached content is still soft-fresh (TTL not expired), we are done!
                if !cached_data.is_stale {
                    listener.on_content_ready();
                    return;
                }
            }

            // Extract route and query currently cached layout LFH for revalidation
            let route = extract_route_from_url(&request_url);
            let (cached_lfh, active_registry_hash) = {
                let provider_lock = cache.storage_provider.lock_recover();
                if let Some(provider) = provider_lock.as_ref() {
                    let lfh = provider
                        .get_item("routes".to_string(), route.clone())
                        .ok()
                        .flatten()
                        .and_then(|b| String::from_utf8(b).ok())
                        .unwrap_or_default();

                    let reg = provider
                        .get_item("registry".to_string(), "active_registry_hash".to_string())
                        .ok()
                        .flatten()
                        .and_then(|b| String::from_utf8(b).ok())
                        .unwrap_or_default();

                    (lfh, reg)
                } else {
                    (String::new(), String::new())
                }
            };

            // 4. Build Revalidation Headers
            let mut headers = crate::token_resolver::aether_native_asset_headers();
            headers.insert("X-Aether-Client-Id".to_string(), client_id);

            if !data_hash_val.is_empty() {
                headers.insert("X-Aether-Data-Hash".to_string(), data_hash_val);
            }

            if !active_registry_hash.is_empty() {
                headers.insert("X-Aether-Registry-Hash".to_string(), active_registry_hash);
            }

            // Attach the cached layout hash to trigger differential server-side
            // stripping!
            if !cached_lfh.is_empty() {
                headers.insert("X-Aether-Layout-Hash".to_string(), cached_lfh);
            }

            // Merge dynamic per-request UI headers
            if let Some(extra) = extra_headers {
                for (k, v) in extra {
                    headers.insert(k, v);
                }
            }

            // 5. Execute Network Fetch via the Platform's Native Stack (Cronet/OkHttp/URLSession)
            let response = delegate.fetch_url(request_url.clone(), headers);
            match response.status_code {
                304 => {
                    // Cache Validated: The stale rendered content is still fresh on the server.
                    // Refresh the Soft TTL in SQLite.
                    if let Some(cached_data) = &cached_data_opt {
                        let _ = cache.save_page_data(
                            request_url.clone(),
                            cached_data.data_hash.clone(),
                            cached_data.proto_payload.clone(),
                            3600,   // Refresh soft TTL (e.g., 1 hour)
                            604800, // Maintain 7 days hard TTL
                        );
                    }
                    listener.on_content_ready();
                }
                200 => {
                    // Fresh Content Delivered: Parse the dynamic payload and update the cache.
                    // Extract headers for TTL (or fallback to default 1 hour / 7 days)
                    let soft_ttl =
                        header_value_ignore_ascii_case(&response.headers, "Cache-Control")
                            .and_then(parse_cache_control_max_age)
                            .unwrap_or(3600); // Default 1 hour

                    // The fallback hash is persisted alongside the payload, so it
                    // must be stable across processes and toolchain versions.
                    let fresh_data_hash =
                        header_value_ignore_ascii_case(&response.headers, "X-Aether-Data-Hash")
                            .map(str::to_string)
                            .unwrap_or_else(|| aether_common::lfh(&response.body));

                    // A static layout names the styles and tokens it was built with
                    // without carrying them; fetch any this client lacks from the same
                    // host before the content is reported ready, so it never mounts
                    // with stale styles.
                    let origin = url_origin(&request_url);
                    crate::token_resolver::prepare_native_assets(&response.body, &|path| {
                        let fetched =
                            // `path` is rooted, under the layout's base path.
                            delegate.fetch_url(
                                format!("{origin}/{}", path.trim_start_matches('/')),
                                HashMap::new(),
                            );
                        (fetched.status_code == 200 && !fetched.body.is_empty())
                            .then_some(fetched.body)
                    });

                    // Save the fresh payload to SQLite SWR data cache
                    let _ = cache.save_page_data(
                        request_url.clone(),
                        fresh_data_hash,
                        response.body.clone(),
                        soft_ttl,
                        604800, // 7 days hard max age
                    );

                    // In a production environment, the Rust core would now perform a
                    // background tree diff-patch and push the updates to the viewport canvas.
                    // Here, we trigger Content Ready, signaling the host app that recomposition is
                    // complete.
                    listener.on_content_ready();
                }
                status => {
                    // Server or Transport Error Response
                    if !has_stale_render {
                        let err_msg = header_value_ignore_ascii_case(
                            &response.headers,
                            "X-Aether-Error-Message",
                        )
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("Server or transport error: {}", status));
                        listener.on_load_error(status, err_msg);
                    }
                }
            }
        });
    if spawned.is_err() {
        listener_for_spawn_failure
            .on_load_error(-1, "Could not start the page load thread".to_string());
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl LayoutCache {
    /// Loads the app's bundled `NativeAssetSeed` (the styles and platform
    /// tokens shipped at install time; empty if the app ships none) and
    /// restores any newer copies the server delivered earlier, persisted in
    /// this cache's storage. Call once after `initialize` and before the
    /// first request: the hashes it activates are the ones
    /// `aether_native_asset_headers` reports. Returns `false` when the seed
    /// does not parse.
    pub fn load_native_seed(&self, seed_bytes: Vec<u8>) -> bool {
        crate::token_resolver::load_native_seed(&seed_bytes, self.provider())
    }

    pub fn commit_registry_promotion(&self, _registry_hash: String) -> Result<(), AetherError> {
        // No-op in decoupled platform-native storage architecture.
        // Incremental/atomic swap is handled implicitly by the platform database or our key-value
        // store.
        Ok(())
    }

    pub fn load_page_data(&self, request_url: String) -> Option<AetherPageDataResult> {
        let provider_lock = self.storage_provider.lock_recover();
        let provider = provider_lock.as_ref()?;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        let bytes =
            provider.get_item("page_cache".to_string(), request_url.clone()).ok().flatten()?;
        let unpacked = PackedPageData::unpack(&bytes)?;

        if now > unpacked.hard_max_age_at {
            let _ = provider.remove_item("page_cache".to_string(), request_url.clone());
            return None;
        }

        let is_stale = now > unpacked.expires_at;
        Some(AetherPageDataResult {
            data_hash: unpacked.data_hash,
            proto_payload: unpacked.proto_payload,
            is_stale,
        })
    }

    pub fn save_page_data(
        &self,
        request_url: String,
        data_hash: String,
        proto_payload: Vec<u8>,
        soft_ttl_secs: i64,
        hard_max_age_secs: i64,
    ) -> Result<(), AetherError> {
        let provider_lock = self.storage_provider.lock_recover();
        let provider = provider_lock.as_ref().ok_or_else(|| AetherError::DatabaseError {
            details: "Storage provider not initialized".to_string(),
        })?;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at = now.saturating_add(soft_ttl_secs);
        let hard_max_age_at = now.saturating_add(hard_max_age_secs);
        let ttl_secs = hard_max_age_secs.clamp(1, i32::MAX as i64) as i32;

        let packed = PackedPageData { expires_at, hard_max_age_at, data_hash, proto_payload };

        provider
            .set_item("page_cache".to_string(), request_url.clone(), packed.pack(), ttl_secs)
            .map_err(|e| AetherError::DatabaseError {
            details: format!("Failed to save page data to platform storage: {}", e),
        })?;

        Ok(())
    }

    pub fn db_clear_namespace(&self, namespace_id: String) -> Result<(), AetherError> {
        {
            let prefix = format!("{}:", namespace_id);
            let mut cache = self.mem_cache.write_recover();
            cache.retain(|k, _| !k.starts_with(&prefix));
            let mut usage = self.mem_usage.lock_recover();
            let freed = usage.namespace_bytes.remove(&namespace_id).unwrap_or(0);
            usage.total_bytes = usage.total_bytes.saturating_sub(freed);
        }

        let provider = self.require_provider()?;
        provider.clear_namespace(namespace_id.clone()).map_err(|e| AetherError::DatabaseError {
            details: format!("Failed to clear namespace: {}", e),
        })?;

        Ok(())
    }

    /// Clears cached route data (`page_cache` SWR payloads and pre-derived route
    /// layouts) while preserving compiled layouts (`layouts`, `routes`,
    /// `route_trust`, `registry`), style tables, and design tokens
    /// (`STATE_SEMANTICS.md` §22 rule 4).
    pub fn clear_route_data_cache(&self) {
        let _ = self.db_clear_namespace("page_cache".to_string());
        global_pre_derived_cache().clear();
    }
}

struct PackedPageData {
    expires_at: i64,
    hard_max_age_at: i64,
    data_hash: String,
    proto_payload: Vec<u8>,
}

impl PackedPageData {
    fn pack(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&self.expires_at.to_be_bytes());
        bytes.extend_from_slice(&self.hard_max_age_at.to_be_bytes());
        let hash_bytes = self.data_hash.as_bytes();
        bytes.extend_from_slice(&(hash_bytes.len() as u32).to_be_bytes());
        bytes.extend_from_slice(hash_bytes);
        bytes.extend_from_slice(&self.proto_payload);
        bytes
    }

    fn unpack(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 20 {
            return None;
        }
        let expires_at = i64::from_be_bytes(bytes[0..8].try_into().ok()?);
        let hard_max_age_at = i64::from_be_bytes(bytes[8..16].try_into().ok()?);
        let hash_len = u32::from_be_bytes(bytes[16..20].try_into().ok()?) as usize;
        let hash_end = 20usize.checked_add(hash_len)?;
        if bytes.len() < hash_end {
            return None;
        }
        let data_hash = String::from_utf8(bytes[20..hash_end].to_vec()).ok()?;
        let proto_payload = bytes[hash_end..].to_vec();
        Some(Self { expires_at, hard_max_age_at, data_hash, proto_payload })
    }
}

// --- MISSING FFI TYPE DEFINITIONS APPENDED FOR SWR CACHING ---

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone)]
pub struct NetworkResponse {
    pub status_code: i32,
    pub headers: std::collections::HashMap<String, String>,
    pub body: Vec<u8>,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct AetherPageDataResult {
    pub data_hash: String,
    pub proto_payload: Vec<u8>,
    pub is_stale: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_ingest_delta_bundle(
    delta_proto_bytes: Vec<u8>, // Accepts binary Protobuf bytes directly!
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Result<(), AetherError> {
    let delta_bundle = repository_bundle_rust_proto::ProtoRepositoryBundle::parse(
        &delta_proto_bytes,
    )
    .map_err(|e| AetherError::ParseError {
        details: format!("Invalid binary delta bundle format: {:?}", e),
    })?;

    // Every string in the bundle came off the wire; a non-UTF-8 field is a
    // malformed bundle, not a reason to abort the process.
    fn utf8<'a>(
        field: &'static str,
        value: Result<&'a str, impl std::fmt::Debug>,
    ) -> Result<&'a str, AetherError> {
        value.map_err(|e| AetherError::ParseError {
            details: format!("Delta bundle field '{}' is not valid UTF-8: {:?}", field, e),
        })
    }

    let provider = layout_cache.require_provider()?;

    // Save active registry hash under a well-known key
    let bundle_id = utf8("bundle_id", delta_bundle.bundle_id().to_str())?;
    provider
        .set_item(
            "registry".to_string(),
            "active_registry_hash".to_string(),
            bundle_id.as_bytes().to_vec(),
            -1,
        )
        .map_err(|e| AetherError::DatabaseError {
            details: format!("Failed to write active registry hash: {}", e),
        })?;

    // 1. Write layouts and route mappings
    for (route, template) in delta_bundle.layouts().iter() {
        let hash = utf8("layouts.lfh", template.lfh().to_str())?;
        if !template.visual_tree().is_empty() {
            let stored_bytes: std::borrow::Cow<'_, [u8]> =
                if template.has_state_delta() && !template.state_delta().operations().is_empty() {
                    let mut env = ProtoLayoutResponse::new();
                    env.set_lfh(hash.to_string());
                    env.set_visual_tree(template.visual_tree().to_vec());
                    env.set_state_delta(template.state_delta().to_owned());
                    if let Ok(sh) = template.style_hash().to_str() {
                        if !sh.is_empty() {
                            env.set_styles_hash(sh.to_string());
                        }
                    }
                    env.set_is_trusted(template.is_trusted());
                    match env.serialize() {
                        Ok(bytes) => std::borrow::Cow::Owned(bytes.to_vec()),
                        Err(_) => std::borrow::Cow::Borrowed(template.visual_tree()),
                    }
                } else {
                    std::borrow::Cow::Borrowed(template.visual_tree())
                };
            LayoutCache::store_layout_bytes(
                provider.as_ref(),
                hash,
                &stored_bytes,
                "layout payload",
            )?;
        }
        provider
            .set_item(
                "routes".to_string(),
                utf8("layouts.route", route.to_str())?.to_string(),
                hash.as_bytes().to_vec(),
                -1,
            )
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to write route manifest: {}", e),
            })?;
        // The route's trust, as the bundler decided it from `sandbox.trusted_routes`.
        let allowed_rpcs = template
            .allowed_rpcs()
            .iter()
            .filter_map(|r| r.to_str().ok().map(str::to_string))
            .collect::<Vec<_>>();
        LayoutCache::store_route_trust(
            provider.as_ref(),
            utf8("layouts.route", route.to_str())?,
            hash,
            template.is_trusted(),
            &allowed_rpcs,
        )?;
    }

    // 2. Write sub-templates
    for (path, template) in delta_bundle.sub_templates().iter() {
        let hash = utf8("sub_templates.lfh", template.lfh().to_str())?;
        if !template.visual_tree().is_empty() {
            LayoutCache::store_layout_bytes(
                provider.as_ref(),
                hash,
                template.visual_tree(),
                "sub-template",
            )?;
        }
        provider
            .set_item(
                "routes".to_string(),
                utf8("sub_templates.path", path.to_str())?.to_string(),
                hash.as_bytes().to_vec(),
                -1,
            )
            .map_err(|e| AetherError::DatabaseError {
                details: format!("Failed to write sub-template route: {}", e),
            })?;
    }

    // 3. Native assets: the bundle's StyleTable and platform tokens.
    if delta_bundle.has_native_assets() {
        crate::token_resolver::attach_native_asset_provider(provider.clone());
        let seed = delta_bundle.native_assets();
        if !seed.style_table().is_empty() {
            crate::token_resolver::ingest_native_asset(
                crate::token_resolver::NativeAssetKind::StyleTable,
                seed.style_table(),
            );
        }
        if !seed.tokens().is_empty() {
            crate::token_resolver::ingest_native_asset(
                crate::token_resolver::NativeAssetKind::Tokens,
                seed.tokens(),
            );
        }
        if !seed.icon_bundle().is_empty() {
            crate::token_resolver::ingest_native_asset(
                crate::token_resolver::NativeAssetKind::IconBundle,
                seed.icon_bundle(),
            );
        }
    }

    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_cache_ad_hoc_layout(
    route: String,
    layout_bytes: Vec<u8>,
    layout_hash: String,
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Result<(), AetherError> {
    let provider = layout_cache.require_provider()?;

    // 1. Write layout payload (with its fingerprint)
    LayoutCache::store_layout_bytes(
        provider.as_ref(),
        &layout_hash,
        &layout_bytes,
        "ad-hoc layout",
    )?;

    // 2. Write route mapping (overwriting bundle's mapping!)
    provider
        .set_item("routes".to_string(), route.clone(), layout_hash.as_bytes().to_vec(), -1)
        .map_err(|e| AetherError::DatabaseError {
            details: format!("Failed to link ad-hoc layout: {}", e),
        })?;

    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_load_layout(
    route: String,
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Option<Vec<u8>> {
    let provider = layout_cache.provider()?;

    // 1. Get layout hash from route mapping
    let hash_bytes = provider.get_item("routes".to_string(), route.clone()).ok().flatten()?;
    let hash = String::from_utf8(hash_bytes).ok()?;

    // 2. Get layout bytes from layout hash, fingerprint-checked
    layout_cache.load_layout_by_hash(hash)
}

/// Makes a fetched route or lazy-view response whole against the layouts this client holds,
/// keyed by LFH (installed bundle layouts and every layout fetched before):
///
/// * A `LayoutResponse` that carries its layout is returned as it is, and its layout is kept under
///   its LFH, so a later answer for the same layout can omit it.
/// * A `LayoutResponse` without a layout (the server or the developer's server knew this client
///   holds it, and sent only the route's state) gets the held layout spliced in.
/// * Anything else (a bare `UIScreen`, a bundle) is returned unchanged.
///
/// `None` when the response omits a layout this client does not hold: the caller fetches again
/// without advertising any LFH.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_complete_layout_response(
    response_bytes: Vec<u8>,
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Option<Vec<u8>> {
    let (stripped, _) = crate::upb_node_tree::split_dev_marker(&response_bytes);
    if crate::upb_parser::looks_like_bare_ui_screen(stripped) {
        return Some(response_bytes);
    }
    let Ok(mut response) = ProtoLayoutResponse::parse(stripped) else {
        return Some(response_bytes);
    };
    let lfh = response.lfh().to_str().unwrap_or_default().to_string();
    if !lfh.starts_with(aether_common::LFH_PREFIX) {
        return Some(response_bytes);
    }
    let has_rooted_visual_tree = !response.visual_tree().is_empty() && {
        let (vt_stripped, _) = crate::upb_node_tree::split_dev_marker(response.visual_tree());
        ProtoUiScreen::parse(vt_stripped).is_ok_and(|s| s.has_root())
    };
    if has_rooted_visual_tree {
        if let Some(provider) = layout_cache.provider() {
            // An LFH names one layout, so a copy already held under it is the same layout. It is
            // kept rather than overwritten: an installed route's copy is an envelope that also
            // carries the route's initial `state_delta`, which this bare visual tree would drop
            // from every later offline or installed-first resolution of the route.
            let already_held = provider
                .get_item("layouts".to_string(), lfh.clone())
                .ok()
                .flatten()
                .is_some_and(|held| !held.is_empty());
            if !already_held {
                // A cache write failing only costs a later full response.
                let _ = LayoutCache::store_layout_bytes(
                    provider.as_ref(),
                    &lfh,
                    response.visual_tree(),
                    "fetched layout",
                );
            }
        }
        return Some(response_bytes);
    }
    let held = layout_cache.load_layout_by_hash(lfh)?;
    let held_vt: Vec<u8> = match crate::upb_parser::parse_layout_envelope(&held) {
        Some(env) if !env.visual_tree().is_empty() => env.visual_tree().to_vec(),
        _ => held,
    };
    if let Ok(held_screen) = ProtoUiScreen::parse(&held_vt) {
        let held_style_hash = held_screen.style_table_hash().to_str().unwrap_or_default();
        if !held_style_hash.is_empty() {
            let resp_style_hash = response.styles_hash().to_str().unwrap_or_default().to_string();
            if !resp_style_hash.is_empty() && held_style_hash != resp_style_hash {
                return None;
            }
            if resp_style_hash.is_empty() && held_style_hash.starts_with("st_") {
                if let Ok(table) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() {
                    if table.loaded_hash.starts_with("st_") && held_style_hash != table.loaded_hash
                    {
                        return None;
                    }
                }
            }
        }
    }
    response.set_visual_tree(held_vt);
    response.serialize().ok().map(|b| b.to_vec())
}

/// Namespace of per-route trust records, keyed by route: the route's `ProtoLayoutTemplate`
/// without its visual tree (`lfh`, `is_trusted`, `allowed_rpcs`). A record vouches only for the
/// layout whose hash it names, so a later write of the route's mapping that does not write a
/// record (an ad-hoc cache of a fetched layout) leaves the route untrusted.
const ROUTE_TRUST_NAMESPACE: &str = "route_trust";

/// A route's installed layout and the trust the bundler gave it from `sandbox.trusted_routes`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, PartialEq)]
pub struct RouteLayout {
    /// The route key the cache matched (see [`route_key_candidates`]).
    pub route: String,
    pub lfh: String,
    pub layout_bytes: Vec<u8>,
    /// False unless a trust record names exactly this layout and marks it trusted.
    pub is_trusted: bool,
    /// RPC endpoints the route's scripts may call when untrusted; empty without a record.
    pub allowed_rpcs: Vec<String>,
}

/// The route keys a navigation `path` may be cached under, most specific first: the path without
/// query, fragment, surrounding slashes or `.pb` (`index` for the root), then its `/index` form or
/// the form without `/index`, then the same without the `_aether/` base path. Absolute URLs have
/// no local copy and yield nothing.
pub fn route_key_candidates(path: &str) -> Vec<String> {
    fn push(out: &mut Vec<String>, key: &str) {
        if !key.is_empty() && !out.iter().any(|k| k == key) {
            out.push(key.to_string());
        }
    }
    fn push_with_index_forms(out: &mut Vec<String>, key: &str) {
        push(out, key);
        if key == "index" {
            return;
        }
        match key.strip_suffix("/index") {
            Some(parent) => push(out, parent),
            None => push(out, &format!("{key}/index")),
        }
    }
    if path.contains("://") {
        return Vec::new();
    }
    let bare = path.split(['?', '#']).next().unwrap_or("").trim_matches('/');
    let bare = bare.strip_suffix(".pb").unwrap_or(bare);
    let key = if bare.is_empty() { "index" } else { bare };
    let mut out = Vec::new();
    push_with_index_forms(&mut out, key);
    if let Some(rest) = key.strip_prefix("_aether/") {
        push_with_index_forms(&mut out, rest);
    }
    out
}

impl LayoutCache {
    /// Writes `route`'s trust record for the layout `lfh`.
    pub(crate) fn store_route_trust(
        provider: &dyn AetherStorageProvider,
        route: &str,
        lfh: &str,
        is_trusted: bool,
        allowed_rpcs: &[String],
    ) -> Result<(), AetherError> {
        let mut record = ProtoLayoutTemplate::new();
        record.set_lfh(lfh);
        record.set_is_trusted(is_trusted);
        for rpc in allowed_rpcs {
            record.allowed_rpcs_mut().push(rpc.as_str());
        }
        let bytes = record.serialize().map_err(|e| AetherError::ParseError {
            details: format!("Failed to encode route trust record: {e:?}"),
        })?;
        provider.set_item(ROUTE_TRUST_NAMESPACE.to_string(), route.to_string(), bytes, -1).map_err(
            |e| AetherError::DatabaseError {
                details: format!("Failed to write route trust record: {}", e),
            },
        )
    }

    /// `route`'s trust for the layout `lfh`: `(is_trusted, allowed_rpcs)`, or untrusted with no
    /// RPCs when there is no record, it does not parse, or it names another layout.
    fn route_trust(
        provider: &dyn AetherStorageProvider,
        route: &str,
        lfh: &str,
    ) -> (bool, Vec<String>) {
        let Some(bytes) =
            provider.get_item(ROUTE_TRUST_NAMESPACE.to_string(), route.to_string()).ok().flatten()
        else {
            return (false, Vec::new());
        };
        let Ok(record) = ProtoLayoutTemplate::parse(&bytes) else {
            return (false, Vec::new());
        };
        if record.lfh().to_str().ok() != Some(lfh) {
            return (false, Vec::new());
        }
        let rpcs = record
            .allowed_rpcs()
            .iter()
            .filter_map(|r| r.to_str().ok().map(str::to_string))
            .collect();
        (record.is_trusted(), rpcs)
    }

    /// The cached layout of the route `path` names (see [`route_key_candidates`]) with its trust.
    pub fn resolve_route(&self, path: &str) -> Option<RouteLayout> {
        let provider = self.provider()?;
        for route in route_key_candidates(path) {
            let Some(hash_bytes) =
                provider.get_item("routes".to_string(), route.clone()).ok().flatten()
            else {
                continue;
            };
            let Ok(lfh) = String::from_utf8(hash_bytes) else { continue };
            let Some(layout_bytes) = self.load_layout_by_hash(lfh.clone()) else { continue };
            let (is_trusted, allowed_rpcs) = Self::route_trust(provider.as_ref(), &route, &lfh);
            return Some(RouteLayout { route, lfh, layout_bytes, is_trusted, allowed_rpcs });
        }
        None
    }
}

/// The local copy of the route `path` names, with the trust it was installed with (see
/// [`RouteLayout`]). `None` when the cache holds no layout for it.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_resolve_route(
    path: String,
    layout_cache: std::sync::Arc<LayoutCache>,
) -> Option<RouteLayout> {
    layout_cache.resolve_route(&path)
}

/// The app's policy for routes from origins it does not own (`app_kind` and
/// `sandbox.external_routes`), as stamped into the bundle it ships. See
/// `aether_common::app_policy`.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientAppPolicy {
    /// A developer host: an app that exists to open other developers' apps.
    pub dev_host: bool,
    /// Origins the app may open in-app: `"*"`, an origin, or an origin whose host starts
    /// with `*.`.
    pub external_allow: Vec<String>,
    /// Whether allowed origins' own servers decide their routes' trust. Never set without
    /// `dev_host`.
    pub per_origin_trust: bool,
    /// Whether trusted, non-MCP-guest routes may issue plain `http://` script fetches to strict
    /// loopback hosts (`127.0.0.1`, `localhost`, `::1`).
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi(default = false)
    )]
    pub allow_loopback_http: bool,
}

/// How an app may open a URL from an origin it does not own.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientExternalAccess {
    /// Not in-app: the system browser opens it.
    Refuse,
    /// In-app, untrusted.
    Untrusted,
    /// In-app, in a session of its own, trusted as its own server says.
    PerOrigin,
}

/// The app policy in `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app ships), or the
/// closed default when the bundle does not parse or carries none: an ordinary app that opens no
/// foreign origin in-app. Per-origin trust outside a developer host is dropped here, as the
/// bundler refuses it there.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_app_policy(bundle_bytes: Vec<u8>) -> ClientAppPolicy {
    use repository_bundle_rust_proto::app_policy::{AppKind, ExternalTrust};
    let Ok(bundle) = ProtoRepositoryBundle::parse(&bundle_bytes) else {
        return ClientAppPolicy::default();
    };
    if !bundle.has_app_policy() {
        return ClientAppPolicy::default();
    }
    let policy = bundle.app_policy();
    let dev_host = policy.app_kind() == AppKind::DevHost;
    ClientAppPolicy {
        dev_host,
        external_allow: policy
            .external_allow()
            .iter()
            .filter_map(|o| o.to_str().ok().map(str::to_string))
            .collect(),
        per_origin_trust: dev_host && policy.external_trust() == ExternalTrust::PerOrigin,
        allow_loopback_http: policy.allow_loopback_http(),
    }
}

/// The path the app's server mounts its routes under (`base_path`), as stamped into
/// `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app ships), normalized; empty when the
/// bundle does not parse or the app is mounted at the root.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_base_path(bundle_bytes: Vec<u8>) -> String {
    ProtoRepositoryBundle::parse(&bundle_bytes)
        .map(|bundle| {
            aether_common::route::normalize_base_path(bundle.base_path().to_str().unwrap_or(""))
        })
        .unwrap_or_default()
}

/// `route` as the app's server mounts it under `base_path` (see
/// `aether_common::route::apply_base_path`): the path native clients request an app route or a
/// lazy view at.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_apply_base_path(route: String, base_path: String) -> String {
    aether_common::route::apply_base_path(&route, &base_path)
}

/// The URL path of `route`'s native page under `base_path`
/// (`aether_common::route_url::route_url`, `RouteFormat::Pb`):
/// `/site/studio.pb` for `/studio` under `/site`, `/site/index.pb` for `/`.
/// Clients always fetch this explicit file: a static host serves it as is,
/// and `aether_server` strips the extension and renders the route. Absolute
/// URLs, `#anchor`s and query-only targets are returned as they are.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_route_url(route: String, base_path: String) -> String {
    aether_common::route_url::route_url(
        &route,
        &base_path,
        aether_common::route_url::RouteFormat::Pb,
    )
}

/// The `base_path` (`sys.base_path`) stamped into a serialized
/// `LayoutResponse`, normalized; empty when there is none or the bytes are
/// not a `LayoutResponse`. A page fetched from a static host names where the
/// app's other routes and assets are with it; hosts prefer it over the shipped
/// bundle's ([`aetherux_client_base_path`]) when it is non-empty.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_layout_base_path(layout_bytes: Vec<u8>) -> String {
    crate::upb_parser::parse_layout_envelope(&layout_bytes)
        .map(|resp| {
            aether_common::route::normalize_base_path(resp.base_path().to_str().unwrap_or(""))
        })
        .unwrap_or_default()
}

/// How an app with `policy` may open `url`. Anything but an http(s) URL with a host is refused.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_external_access(
    policy: ClientAppPolicy,
    url: String,
) -> ClientExternalAccess {
    use aether_common::app_policy::{AppKind, AppPolicy, ExternalAccess, ExternalTrust};
    let policy = AppPolicy {
        app_kind: if policy.dev_host { AppKind::DevHost } else { AppKind::App },
        external_allow: policy.external_allow,
        external_trust: if policy.dev_host && policy.per_origin_trust {
            ExternalTrust::PerOrigin
        } else {
            ExternalTrust::Untrusted
        },
        allow_loopback_http: policy.allow_loopback_http,
    };
    match policy.external_access(&url) {
        ExternalAccess::Refuse => ClientExternalAccess::Refuse,
        ExternalAccess::Untrusted => ClientExternalAccess::Untrusted,
        ExternalAccess::PerOrigin => ClientExternalAccess::PerOrigin,
    }
}

/// Whether a developer host with `policy` may show `url`'s origin in a session only once its
/// server answers as an `aether dev` server (`X-Aether-Token`): everything but loopback and the
/// origins `allow` names exactly. See `aether_common::app_policy::AppPolicy::requires_dev_server`.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_requires_dev_server(policy: ClientAppPolicy, url: String) -> bool {
    use aether_common::app_policy::{AppKind, AppPolicy, ExternalTrust};
    let policy = AppPolicy {
        app_kind: if policy.dev_host { AppKind::DevHost } else { AppKind::App },
        external_allow: policy.external_allow,
        external_trust: ExternalTrust::Untrusted,
        allow_loopback_http: false,
    };
    policy.requires_dev_server(&url)
}

/// Credentials a request carries (`EndpointAuth` in `layout.proto`; see `aether_common::auth`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientEndpointAuth {
    /// No credentials.
    #[default]
    None,
    /// The platform cookie jar, scoped to the allowed origins.
    Cookie,
    /// `Authorization: Bearer <token>` from the `CredentialProvider`.
    Bearer,
    /// A header map the `CredentialProvider` defines.
    Session,
}

impl ClientEndpointAuth {
    /// From the `EndpointAuth` proto number (`ServerActionParams.auth`); unknown numbers are none.
    pub fn from_proto_number(n: i32) -> Self {
        match n {
            1 => Self::Cookie,
            2 => Self::Bearer,
            3 => Self::Session,
            _ => Self::None,
        }
    }

    fn to_common(self) -> aether_common::endpoints::EndpointAuth {
        use aether_common::endpoints::EndpointAuth;
        match self {
            Self::None => EndpointAuth::None,
            Self::Cookie => EndpointAuth::Cookie,
            Self::Bearer => EndpointAuth::Bearer,
            Self::Session => EndpointAuth::Session,
        }
    }

    fn from_common(auth: aether_common::endpoints::EndpointAuth) -> Self {
        use aether_common::endpoints::EndpointAuth;
        match auth {
            EndpointAuth::None => Self::None,
            EndpointAuth::Cookie => Self::Cookie,
            EndpointAuth::Bearer => Self::Bearer,
            EndpointAuth::Session => Self::Session,
        }
    }
}

/// The app's credential policy (`AppPolicy.auth` / `auth_origins`), as stamped into the bundle it
/// ships. Like [`ClientAppPolicy`], clients read it only from that bundle, never from a server.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientAuthPolicy {
    /// Whether the app may carry credentials at all: false without a bundled policy, and always
    /// false for a developer host, which opens other origins' apps and must never hand them the
    /// host's credentials.
    pub enabled: bool,
    /// The app default for its own route, layout, lazy-view and resource requests.
    pub mode: ClientEndpointAuth,
    /// Origins besides the app's own that may receive credentials.
    pub origins: Vec<String>,
}

/// What a request is for, as far as credentials are concerned (`aether_common::auth`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientAuthRequestKind {
    ServerAction,
    Route,
    Layout,
    LazyView,
    Resource,
    Media,
    ScriptFetch,
    Notifications,
}

/// The credential policy in `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app ships),
/// or the closed default (`enabled: false`, no credentials anywhere) when the bundle does not
/// parse or carries none, or describes a developer host.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_auth_policy(bundle_bytes: Vec<u8>) -> ClientAuthPolicy {
    use repository_bundle_rust_proto::app_policy::AppKind;
    let Ok(bundle) = ProtoRepositoryBundle::parse(&bundle_bytes) else {
        return ClientAuthPolicy::default();
    };
    if !bundle.has_app_policy() {
        return ClientAuthPolicy::default();
    }
    let policy = bundle.app_policy();
    if policy.app_kind() == AppKind::DevHost {
        return ClientAuthPolicy::default();
    }
    ClientAuthPolicy {
        enabled: true,
        mode: ClientEndpointAuth::from_proto_number(i32::from(policy.auth())),
        origins: policy
            .auth_origins()
            .iter()
            .filter_map(|o| o.to_str().ok().map(str::to_string))
            .collect(),
    }
}

/// Which credentials a request carries under `policy` (STATE_SEMANTICS.md §22 rule 1):
/// [`ClientEndpointAuth::None`] unless the policy is enabled, the request is an Aether request
/// from a trusted route, its mode is enabled (`endpoint_auth`, the `ServerActionParams.auth`
/// number, for server actions; the policy default otherwise), and `url` is on `app_origin` or an
/// auth origin.
///
/// Pass `url` resolved, as sent. A bare path counts as the app's own server, so a request in a
/// foreign origin's session must be resolved against that origin first.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_auth_attachment(
    policy: ClientAuthPolicy,
    kind: ClientAuthRequestKind,
    url: String,
    app_origin: String,
    endpoint_auth: i32,
    trusted: bool,
) -> ClientEndpointAuth {
    use aether_common::auth::{AuthPolicy, AuthRequest, AuthRequestKind};
    if !policy.enabled {
        return ClientEndpointAuth::None;
    }
    let policy = AuthPolicy { mode: policy.mode.to_common(), origins: policy.origins };
    let kind = match kind {
        ClientAuthRequestKind::ServerAction => AuthRequestKind::ServerAction,
        ClientAuthRequestKind::Route => AuthRequestKind::Route,
        ClientAuthRequestKind::Layout => AuthRequestKind::Layout,
        ClientAuthRequestKind::LazyView => AuthRequestKind::LazyView,
        ClientAuthRequestKind::Resource => AuthRequestKind::Resource,
        ClientAuthRequestKind::Media => AuthRequestKind::Media,
        ClientAuthRequestKind::ScriptFetch => AuthRequestKind::ScriptFetch,
        ClientAuthRequestKind::Notifications => AuthRequestKind::Notifications,
    };
    ClientEndpointAuth::from_common(policy.attachment(&AuthRequest {
        kind,
        url: &url,
        app_origin: &app_origin,
        endpoint_auth: ClientEndpointAuth::from_proto_number(endpoint_auth).to_common(),
        trusted,
    }))
}

/// The app's media capabilities (`AppPolicy.media`), as stamped into the bundle it ships
/// (STATE_SEMANTICS.md §23). Clients clamp each node's `media_background`, `media_pip` and
/// `media_remote_playback` to it (`aether_common::media::clamp_capabilities`).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientMediaPolicy {
    pub background_audio: bool,
    pub pip: bool,
    /// `"airplay"`, `"web"` and `"cast"`, as configured.
    pub remote_playback: Vec<String>,
    /// Empty: the Default Media Receiver.
    pub cast_receiver_app_id: String,
    /// Whether any compiled node sets `media_remote_playback`.
    pub remote_playback_used: bool,
}

/// The media policy in `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app ships), or
/// the closed default (nothing enabled) when the bundle does not parse, carries none, or
/// describes a developer host.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_media_policy(bundle_bytes: Vec<u8>) -> ClientMediaPolicy {
    use repository_bundle_rust_proto::app_policy::AppKind;
    let Ok(bundle) = ProtoRepositoryBundle::parse(&bundle_bytes) else {
        return ClientMediaPolicy::default();
    };
    if !bundle.has_app_policy() {
        return ClientMediaPolicy::default();
    }
    let policy = bundle.app_policy();
    if policy.app_kind() == AppKind::DevHost || !policy.has_media() {
        return ClientMediaPolicy::default();
    }
    let media = policy.media();
    ClientMediaPolicy {
        background_audio: media.background_audio(),
        pip: media.pip(),
        remote_playback: media
            .remote_playback()
            .iter()
            .filter_map(|r| r.to_str().ok().map(str::to_string))
            .filter(|r| aether_common::media::RemotePlaybackRoute::parse(r).is_some())
            .collect(),
        cast_receiver_app_id: media.cast_receiver_app_id().to_str().unwrap_or("").to_string(),
        remote_playback_used: media.remote_playback_used(),
    }
}

/// One Android notification channel declared in `AppPolicy.notifications` (`STATE_SEMANTICS.md`
/// §25).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientNotificationChannelPolicy {
    pub id: String,
    pub name: String,
    pub importance: String,
    pub description: String,
}

/// The app's push notification policy (`AppPolicy.notifications`), as stamped into the bundle
/// (`STATE_SEMANTICS.md` §25).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientNotificationsPolicy {
    pub enabled: bool,
    pub register_endpoint: String,
    pub unregister_endpoint: String,
    pub foreground: String,
    pub android_transport: String,
    pub android_channels: Vec<ClientNotificationChannelPolicy>,
    pub web_vapid_public_key: String,
    pub app_routes: Vec<String>,
}

/// The push notification policy in `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app
/// ships), or the closed default (`enabled: false`) when the bundle does not parse, carries none,
/// or describes a developer host.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_notifications_policy(bundle_bytes: Vec<u8>) -> ClientNotificationsPolicy {
    use aether_common::notifications::{
        NotificationChannelImportance, NotificationsForeground, DEFAULT_ANDROID_PUSH_TRANSPORT,
        DEFAULT_PUSH_REGISTER_ENDPOINT, DEFAULT_PUSH_UNREGISTER_ENDPOINT,
    };
    use repository_bundle_rust_proto::app_policy::AppKind;
    let Ok(bundle) = ProtoRepositoryBundle::parse(&bundle_bytes) else {
        return ClientNotificationsPolicy::default();
    };
    if !bundle.has_app_policy() {
        return ClientNotificationsPolicy::default();
    }
    let policy = bundle.app_policy();
    if policy.app_kind() == AppKind::DevHost || !policy.has_notifications() {
        return ClientNotificationsPolicy::default();
    }
    let notif = policy.notifications();
    if !notif.enabled() {
        return ClientNotificationsPolicy::default();
    }
    let register_raw = notif.register_endpoint().to_str().unwrap_or("").trim();
    let register_endpoint = if register_raw.is_empty() {
        DEFAULT_PUSH_REGISTER_ENDPOINT.to_string()
    } else {
        register_raw.to_string()
    };
    let unregister_raw = notif.unregister_endpoint().to_str().unwrap_or("").trim();
    let unregister_endpoint = if unregister_raw.is_empty() {
        DEFAULT_PUSH_UNREGISTER_ENDPOINT.to_string()
    } else {
        unregister_raw.to_string()
    };
    let foreground = NotificationsForeground::parse(notif.foreground().to_str().unwrap_or(""))
        .unwrap_or_default()
        .as_str()
        .to_string();
    let transport_raw = notif.android_transport().to_str().unwrap_or("").trim();
    let android_transport = if transport_raw.is_empty() {
        DEFAULT_ANDROID_PUSH_TRANSPORT.to_string()
    } else {
        transport_raw.to_string()
    };
    let android_channels = notif
        .android_channels()
        .iter()
        .filter_map(|ch| {
            let id = ch.id().to_str().ok()?.trim().to_string();
            let name = ch.name().to_str().ok()?.trim().to_string();
            if id.is_empty() || name.is_empty() {
                return None;
            }
            let importance =
                NotificationChannelImportance::parse(ch.importance().to_str().unwrap_or(""))
                    .unwrap_or_default()
                    .as_str()
                    .to_string();
            let description = ch.description().to_str().unwrap_or("").trim().to_string();
            Some(ClientNotificationChannelPolicy { id, name, importance, description })
        })
        .collect();
    let web_vapid_public_key =
        notif.web_vapid_public_key().to_str().unwrap_or("").trim().to_string();
    let mut app_routes: Vec<String> = notif
        .app_routes()
        .iter()
        .filter_map(|r| {
            r.to_str().ok().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
        })
        .collect();
    if app_routes.is_empty() {
        app_routes = bundle
            .layouts()
            .keys()
            .filter_map(|k| {
                k.to_str().ok().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
            })
            .collect();
        app_routes.sort();
        app_routes.dedup();
    }
    ClientNotificationsPolicy {
        enabled: true,
        register_endpoint,
        unregister_endpoint,
        foreground,
        android_transport,
        android_channels,
        web_vapid_public_key,
        app_routes,
    }
}

/// The server-action path patterns the app queues while offline (`AppPolicy.offline.queue`,
/// STATE_SEMANTICS.md §6a) in `bundle_bytes` (a serialized `ProtoRepositoryBundle` the app ships):
/// the valid ones (`aether_common::offline::is_valid_queue_pattern`), at most
/// `MAX_QUEUE_PATTERNS`, without duplicates. Empty when the bundle does not parse, carries none,
/// or describes a developer host.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_client_offline_queue(bundle_bytes: Vec<u8>) -> Vec<String> {
    use aether_common::offline::{is_valid_queue_pattern, MAX_QUEUE_PATTERNS};
    use repository_bundle_rust_proto::app_policy::AppKind;
    let Ok(bundle) = ProtoRepositoryBundle::parse(&bundle_bytes) else {
        return Vec::new();
    };
    if !bundle.has_app_policy() {
        return Vec::new();
    }
    let policy = bundle.app_policy();
    if policy.app_kind() == AppKind::DevHost || !policy.has_offline() {
        return Vec::new();
    }
    let mut queue: Vec<String> = Vec::new();
    for pattern in policy.offline().queue().iter() {
        if queue.len() >= MAX_QUEUE_PATTERNS {
            break;
        }
        let Ok(p) = pattern.to_str().map(str::trim) else { continue };
        if is_valid_queue_pattern(p) && !queue.iter().any(|q| q == p) {
            queue.push(p.to_string());
        }
    }
    queue
}

// =========================================================================
// UNIFIED NATIVE SERVING ENGINE (C++ serving stack integration)
// =========================================================================

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct ServingConfig {
    pub enable_cache: bool,
    pub cache_expiration_seconds: u64,
    pub max_threads: u32,
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Clone, Debug)]
pub struct StateDerivationResult {
    pub resolved_layout_bytes: Vec<u8>,
    pub lfh: String,
}

/// Client-side entry point for resolving a layout against a state snapshot.
///
/// `ServingConfig` is accepted by the constructor so the uniffi surface stays
/// source-compatible, but nothing in the mobile engine reads it: caching and
/// threading are owned by `LayoutCache` and `AotEngine` respectively.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
pub struct AetherServingEngine {}

#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherServingEngine {
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi::constructor
    )]
    pub fn new(config: ServingConfig) -> Self {
        let _ = config;
        Self {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(feature = "jit_resolver")]
impl AetherServingEngine {
    /// Evaluates dynamic layout expressions against the state and returns the
    /// resolved layout and the layout fingerprint hash.
    pub fn derive_state(
        &self,
        layout_bytes: Vec<u8>,
        state_json: String,
        experiment_flags_json: String,
    ) -> Result<StateDerivationResult, AetherError> {
        // 1. Setup a temporary state store
        let state_store = std::sync::Arc::new(StateStore::new());

        // Parse and populate state variables
        if !state_json.trim().is_empty() {
            if let Ok(serde_json::Value::Object(map)) =
                serde_json::from_str::<serde_json::Value>(&state_json)
            {
                for (k, v) in map {
                    let val_str = match v {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    state_store.set_state(k, val_str);
                }
            }
        }

        // Inject experiment flags under the sys.experiments namespace
        if !experiment_flags_json.trim().is_empty() {
            if let Ok(serde_json::Value::Object(map)) =
                serde_json::from_str::<serde_json::Value>(&experiment_flags_json)
            {
                for (k, v) in map {
                    let val_str = match v {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    state_store.set_state(format!("sys.experiments.{}", k), val_str);
                }
            }
        }

        // 2. Parse layout into a dummy viewport to resolve dynamic bindings
        let dummy_viewport = std::sync::Arc::new(AetherHostState::new());
        upb_parser::apply_serialized_layout(
            &layout_bytes,
            &dummy_viewport,
            state_store.clone(),
            None,
        )
        .map_err(|e| AetherError::ParseError {
            details: format!("Layout evaluation failed: {:?}", e),
        })?;

        // 3. Extract the fully resolved visual tree as binary protobuf bytes
        let resolved_bytes = dummy_viewport
            .render_tree
            .load()
            .as_ref()
            .map(|t| t.serialize_screen())
            .unwrap_or_else(|| layout_bytes.clone());

        // Compute layout fingerprint
        let fingerprint = aether_common::lfh(&resolved_bytes);

        Ok(StateDerivationResult { resolved_layout_bytes: resolved_bytes, lfh: fingerprint })
    }

    /// Exposes the stable FNV-1a layout fingerprinting directly to GWS C++ callers.
    pub fn compute_lfh(&self, layout_bytes: Vec<u8>) -> String {
        aether_common::lfh(&layout_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    struct MockStorage {
        items: Mutex<HashMap<(String, String), (Vec<u8>, i32)>>,
    }

    impl crate::AetherStorageProvider for MockStorage {
        fn get_item(
            &self,
            namespace: String,
            key: String,
        ) -> Result<Option<Vec<u8>>, crate::StorageError> {
            Ok(self.items.lock().unwrap().get(&(namespace, key)).map(|(v, _)| v.clone()))
        }

        fn set_item(
            &self,
            namespace: String,
            key: String,
            value: Vec<u8>,
            ttl_secs: i32,
        ) -> Result<(), crate::StorageError> {
            self.items.lock().unwrap().insert((namespace, key), (value, ttl_secs));
            Ok(())
        }

        fn remove_item(&self, namespace: String, key: String) -> Result<(), crate::StorageError> {
            self.items.lock().unwrap().remove(&(namespace, key));
            Ok(())
        }

        fn clear_namespace(&self, namespace: String) -> Result<(), crate::StorageError> {
            self.items.lock().unwrap().retain(|(ns, _), _| ns != &namespace);
            Ok(())
        }
    }

    struct MockNet(NetworkResponse);
    impl PlatformNetworkDelegate for MockNet {
        fn fetch_url(&self, _url: String, _headers: HashMap<String, String>) -> NetworkResponse {
            NetworkResponse {
                status_code: self.0.status_code,
                headers: self.0.headers.clone(),
                body: self.0.body.clone(),
            }
        }
    }

    struct MockListener(std::sync::mpsc::SyncSender<Result<(), String>>);
    impl AetherUXViewportListener for MockListener {
        fn on_load_start(&self) {}
        fn on_load_success(&self, _is_stale: bool) {}
        fn on_load_error(&self, _error_code: i32, message: String) {
            let _ = self.0.send(Err(message));
        }
        fn on_content_ready(&self) {
            let _ = self.0.send(Ok(()));
        }
        fn on_scroll(&self, _scroll_x: i32, _scroll_y: i32, _is_dragging: bool) {}
        fn on_action_triggered(&self, _action_id: String, _params: HashMap<String, String>) {}
    }

    #[test]
    fn load_page_handles_lowercase_headers_and_clamps_ttl() {
        assert_eq!(parse_cache_control_max_age("s-maxage=10, MAX-AGE=\"420\""), Some(420));
        assert_eq!(parse_cache_control_max_age("max-age=-10"), None);
        assert_eq!(parse_cache_control_max_age("max-age=\"\"420\"\""), None);

        let storage = Arc::new(MockStorage::default());
        let cache = Arc::new(LayoutCache::new());
        cache.initialize_internal(storage.clone(), None, None, None).unwrap();

        let vp = Arc::new(AetherHostState::new());
        *vp.layout_cache.lock_recover() = Some(cache.clone());

        let mut screen = crate::layout_proto::UIScreen::new();
        screen.set_screen_id("swr_test");
        screen.root_mut().set_id("root");
        let body = screen.serialize().unwrap();

        let mut headers = HashMap::new();
        headers.insert("cache-control".to_string(), "s-maxage=10, max-age=420".to_string());
        headers.insert("x-aether-data-hash".to_string(), "srv-hash-123".to_string());

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        aetherux_viewport_load_page(
            vp.clone(),
            "https://example.com/page".to_string(),
            "client_1".to_string(),
            None,
            Box::new(MockNet(NetworkResponse { status_code: 200, headers, body })),
            Box::new(MockListener(tx)),
        );
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();

        let loaded = cache.load_page_data("https://example.com/page".to_string()).unwrap();
        assert_eq!(loaded.data_hash, "srv-hash-123");
        assert!(!loaded.is_stale);

        let raw = storage
            .get_item("page_cache".to_string(), "https://example.com/page".to_string())
            .unwrap()
            .unwrap();
        let unpacked = PackedPageData::unpack(&raw).unwrap();
        assert!(unpacked.hard_max_age_at > unpacked.expires_at);

        // Lowercased X-Aether-Error-Message header is honored on non-200 responses.
        let mut err_headers = HashMap::new();
        err_headers.insert("x-aether-error-message".to_string(), "Gateway timed out".to_string());
        let (err_tx, err_rx) = std::sync::mpsc::sync_channel(1);
        aetherux_viewport_load_page(
            vp,
            "https://example.com/err".to_string(),
            "client_1".to_string(),
            None,
            Box::new(MockNet(NetworkResponse {
                status_code: 504,
                headers: err_headers,
                body: Vec::new(),
            })),
            Box::new(MockListener(err_tx)),
        );
        let err_res = err_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(err_res, Err("Gateway timed out".to_string()));

        // Large / negative TTLs clamp cleanly rather than overflowing i64 or wrapping i32 negative.
        cache
            .save_page_data(
                "https://example.com/overflow".to_string(),
                "h".to_string(),
                vec![1, 2, 3],
                i64::MAX,
                (i32::MAX as i64) + 1000,
            )
            .unwrap();
        let (_, ttl_clamped) = storage
            .items
            .lock()
            .unwrap()
            .get(&("page_cache".to_string(), "https://example.com/overflow".to_string()))
            .cloned()
            .unwrap();
        assert_eq!(ttl_clamped, i32::MAX);

        cache
            .save_page_data(
                "https://example.com/neg".to_string(),
                "h".to_string(),
                vec![1, 2, 3],
                -10,
                -5,
            )
            .unwrap();
        let (_, ttl_neg) = storage
            .items
            .lock()
            .unwrap()
            .get(&("page_cache".to_string(), "https://example.com/neg".to_string()))
            .cloned()
            .unwrap();
        assert_eq!(ttl_neg, 1);
    }
}
