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

use aether_core::{ActiveStudy, HostResolver};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

use crate::config::ServerConfig;

pub struct FileCacheEntry {
    pub content: String,
    pub modified: std::time::SystemTime,
}

#[derive(Clone, Debug, Default)]
pub struct RuntimeCacheEntry {
    pub content: String,
    pub hash: String,
}

#[derive(Clone, Debug, Default)]
pub struct LfhMeta {
    pub lfh: String,
    pub route: String,
    pub style_hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceChangeRecord {
    pub version: u64,
    pub path: String,
    pub rel_src_path: String,
    pub route: String,
    pub timestamp: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportMode {
    Sse,
    Polling,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectedClientInfo {
    pub id: String,
    pub transport: TransportMode,
    pub platform: String,
    pub client_version: String,
    pub device_name: String,
    pub remote_addr: String,
    pub route: String,
    pub connected_at: u64,
    pub last_seen_at: u64,
    pub channel: String,
}

#[derive(Clone)]
pub struct ServerState {
    pub resolver: Arc<HostResolver>,
    pub hot_reload_tx: Option<broadcast::Sender<String>>,
    pub change_version: Arc<std::sync::atomic::AtomicU64>,
    pub recent_changes: Arc<RwLock<Vec<WorkspaceChangeRecord>>>,
    pub config: ServerConfig,
    pub atomic_registry: Arc<RwLock<aether_web_ssr::FrozenAtomicRegistry>>,
    pub file_cache: Arc<RwLock<HashMap<PathBuf, FileCacheEntry>>>,
    pub jit_cache: Arc<RwLock<HashMap<String, String>>>,
    pub lfh_store: Arc<RwLock<HashMap<String, Arc<LfhMeta>>>>,
    pub runtime_cache: Arc<RwLock<Option<RuntimeCacheEntry>>>,
    pub mode: String,
    pub project_root: PathBuf,
    pub aether_root: PathBuf,
    pub is_ready: Arc<std::sync::atomic::AtomicBool>,
    pub active_sse_clients: Arc<std::sync::atomic::AtomicUsize>,
    pub connected_clients: Arc<RwLock<HashMap<String, ConnectedClientInfo>>>,
    pub next_sse_counter: Arc<std::sync::atomic::AtomicU64>,
    pub compression_dict: Option<Arc<crate::compression::CompressionDictionary>>,
    pub log_buffer: Arc<crate::runtime_logs::LogBuffer>,
    pub authenticator: Option<Arc<dyn crate::auth::Authenticator>>,
    pub layout_provider: Option<Arc<dyn crate::LayoutProvider>>,
    pub push_token_store: Arc<dyn crate::push::PushTokenStore>,
    pub sse_subscribe_tokens: Arc<SseSubscribeTokenStore>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscribeTokenError {
    InvalidOrExpired,
    ChannelForbidden,
}

#[derive(Debug, Clone)]
struct SubscribeTokenEntry {
    principal_id: String,
    channels: Option<Vec<String>>,
    expires_at: std::time::Instant,
}

/// Short-lived, opaque token store for `POST /_aether/api/v1/subscribe/token`
/// and `GET /_aether/api/v1/subscribe`.
///
/// Raw tokens are 256-bit CSPRNG values returned once to the authenticated caller;
/// the store retains only their SHA-256 digests (`[u8; 32]`) with bounded
/// capacity and a short TTL (default 60 seconds).
pub struct SseSubscribeTokenStore {
    entries: std::sync::Mutex<HashMap<[u8; 32], SubscribeTokenEntry>>,
    default_ttl: std::time::Duration,
    max_entries: usize,
}

impl Default for SseSubscribeTokenStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SseSubscribeTokenStore {
    pub const DEFAULT_TTL_SECS: u64 = 60;
    pub const DEFAULT_MAX_ENTRIES: usize = 10_000;

    pub fn new() -> Self {
        Self {
            entries: std::sync::Mutex::new(HashMap::new()),
            default_ttl: std::time::Duration::from_secs(Self::DEFAULT_TTL_SECS),
            max_entries: Self::DEFAULT_MAX_ENTRIES,
        }
    }

    pub fn issue(&self, principal_id: &str, channels: Option<Vec<String>>) -> (String, u64) {
        self.issue_with_ttl(principal_id, channels, self.default_ttl)
    }

    pub fn issue_with_ttl(
        &self,
        principal_id: &str,
        channels: Option<Vec<String>>,
        ttl: std::time::Duration,
    ) -> (String, u64) {
        use base64::Engine as _;
        use rand::RngCore as _;
        use sha2::Digest as _;

        let mut raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw);
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
        let digest: [u8; 32] = sha2::Sha256::digest(token.as_bytes()).into();
        let now = std::time::Instant::now();
        let normalized_channels = match channels {
            Some(list) => {
                let cleaned: Vec<String> = list
                    .into_iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if cleaned.is_empty() {
                    Some(vec!["development".to_string()])
                } else {
                    Some(cleaned)
                }
            }
            None => Some(vec!["development".to_string()]),
        };
        if let Ok(mut guard) = self.entries.lock() {
            guard.retain(|_, entry| entry.expires_at > now);
            while guard.len() >= self.max_entries {
                if let Some(oldest_key) =
                    guard.iter().min_by_key(|(_, entry)| entry.expires_at).map(|(k, _)| *k)
                {
                    guard.remove(&oldest_key);
                } else {
                    break;
                }
            }
            guard.insert(
                digest,
                SubscribeTokenEntry {
                    principal_id: principal_id.to_string(),
                    channels: normalized_channels,
                    expires_at: now + ttl,
                },
            );
        }
        (token, ttl.as_secs())
    }

    pub fn verify(
        &self,
        raw_token: &str,
        requested_channels: &[String],
    ) -> Result<String, SubscribeTokenError> {
        use sha2::Digest as _;

        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return Err(SubscribeTokenError::InvalidOrExpired);
        }
        let digest: [u8; 32] = sha2::Sha256::digest(trimmed.as_bytes()).into();
        let now = std::time::Instant::now();
        let mut guard = self.entries.lock().map_err(|_| SubscribeTokenError::InvalidOrExpired)?;
        let Some(entry) = guard.get(&digest).cloned() else {
            return Err(SubscribeTokenError::InvalidOrExpired);
        };
        if entry.expires_at <= now {
            guard.remove(&digest);
            return Err(SubscribeTokenError::InvalidOrExpired);
        }
        if let Some(ref allowed) = entry.channels {
            let valid = if requested_channels.is_empty() {
                allowed.iter().any(|a| a == "development")
            } else {
                requested_channels.iter().all(|ch| allowed.iter().any(|a| a == ch))
            };
            if !valid {
                return Err(SubscribeTokenError::ChannelForbidden);
            }
        }
        Ok(entry.principal_id)
    }
}

#[derive(Serialize)]
pub struct ApiResponse {
    pub lfh: String,
    pub visual_tree: Option<String>,
    pub dynamic_state: String,
    pub style_content: Option<String>,
    pub style_hash: Option<String>,
}

pub use aether_web_ssr::{format_cache_status, format_server_timing, FragmentTiming, SlotFragment};

/// The dev server's identity, as a developer host sees it: the `X-Aether-Token` response header,
/// `"pairing_token"` in `/_aether/api/dev/clients`, and `?_aether_token=<token>` on the terminal
/// QR code. Development only (see [`dev_pairing_token`]).
///
/// Stable per project and machine ([`load_or_create_dev_server_id`]): restarting `aether dev`
/// keeps it, so a host that trusted this server does not ask again, while another project or
/// another machine answering at the same address has a different one, which the host notices.
///
/// It is not a secret: every response carries it, in clear over plain HTTP. It tells a host that
/// a remembered origin is now a different server; it does not authenticate the server.
fn server_pairing_token(project_root: &std::path::Path) -> &'static str {
    static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TOKEN.get_or_init(|| match dev_server_id_dir() {
        Some(dir) => load_or_create_dev_server_id(&dir, project_root),
        None => random_dev_server_id(),
    })
}

/// [`server_pairing_token`] when `state` is a development server, else `None`.
pub fn dev_pairing_token(state: &ServerState) -> Option<&'static str> {
    (state.mode == "development").then(|| server_pairing_token(&state.project_root))
}

/// Where dev server ids live: `$AETHER_DEV_SERVER_ID_DIR`, else the user's cache directory
/// (`$XDG_CACHE_HOME` or `~/.cache`) under `aether/dev_server_ids`. Kept out of the project, so a
/// checkout copied to another machine does not carry the id along.
fn dev_server_id_dir() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("AETHER_DEV_SERVER_ID_DIR") {
        return Some(dir.into());
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cache")))?;
    Some(cache.join("aether").join("dev_server_ids"))
}

/// The id stored in `dir` for `project_root`, created on first use. A missing, unreadable or
/// malformed file gets a fresh id; one that cannot be written only means the next run mints
/// another (and the host asks again), so this never fails.
pub fn load_or_create_dev_server_id(
    dir: &std::path::Path,
    project_root: &std::path::Path,
) -> String {
    let root = std::fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());
    let file = dir.join(format!("{:016x}", fnv1a_64(root.to_string_lossy().as_bytes())));
    if let Ok(existing) = std::fs::read_to_string(&file) {
        let existing = existing.trim();
        if existing.len() == 32 && existing.chars().all(|c| c.is_ascii_hexdigit()) {
            return existing.to_string();
        }
    }
    let id = random_dev_server_id();
    if std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, &id)).is_err() {
        crate::aether_log!("⚠️  Could not save the dev server id under {}", dir.display());
    }
    id
}

/// FNV-1a 64 of `bytes`: a stable file name for a project path (not a security property).
fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// 128 random bits as 32 hex digits.
fn random_dev_server_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u32(std::process::id());
    h1.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(h1.finish());
    format!("{:016x}{:016x}", h1.finish(), h2.finish())
}

pub fn parse_experiment_header(headers: &axum::http::HeaderMap) -> Vec<ActiveStudy> {
    let mut active_studies = Vec::new();
    let header_val = match headers.get("x-aether-experiments") {
        Some(hv) => match hv.to_str() {
            Ok(s) => s,
            Err(_) => return active_studies,
        },
        None => return active_studies,
    };

    let mut remaining = header_val;
    while let Some(start_idx) = remaining.find('[') {
        let after_start = &remaining[start_idx + 1..];
        if let Some(end_idx) = after_start.find(']') {
            let block = &after_start[..end_idx];
            if let Some(study) = parse_single_study_block(block) {
                active_studies.push(study);
            }
            remaining = &after_start[end_idx + 1..];
        } else {
            break;
        }
    }

    active_studies
}

fn parse_single_study_block(block: &str) -> Option<ActiveStudy> {
    let mut study_id = String::new();
    let mut arm = String::new();
    let mut flags = HashMap::new();

    for part in block.split(';') {
        let mut kv = part.splitn(2, '=');
        let key = kv.next()?.trim();
        let val = kv.next()?.trim();

        if key == "study_id" {
            study_id = val.to_string();
        } else if key == "arm" {
            arm = val.to_string();
        } else if key == "flags" {
            for flag_pair in val.split(',') {
                let mut fkv = flag_pair.splitn(2, ':');
                if let (Some(fk), Some(fv)) = (fkv.next(), fkv.next()) {
                    flags.insert(fk.trim().to_string(), fv.trim().to_string());
                }
            }
        }
    }

    if study_id.is_empty() || arm.is_empty() {
        None
    } else {
        Some(ActiveStudy { study_id, arm, flags })
    }
}

#[cfg(test)]
mod dev_server_id_tests {
    use super::load_or_create_dev_server_id;

    fn scratch(name: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TEST_TMPDIR").map(std::path::PathBuf::from);
        let dir = base
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("dev_server_id_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn stable_per_project_and_distinct_across_projects() {
        let ids = scratch("ids");
        let project_a = scratch("project_a");
        let project_b = scratch("project_b");
        std::fs::create_dir_all(&project_a).unwrap();
        std::fs::create_dir_all(&project_b).unwrap();

        let first = load_or_create_dev_server_id(&ids, &project_a);
        assert_eq!(first.len(), 32);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        // A restart reads the same id back.
        assert_eq!(load_or_create_dev_server_id(&ids, &project_a), first);
        // Another project on this machine is another server.
        assert_ne!(load_or_create_dev_server_id(&ids, &project_b), first);
        // Another machine (another id store) is another server, too.
        assert_ne!(load_or_create_dev_server_id(&scratch("other_machine"), &project_a), first);
    }

    #[test]
    fn a_malformed_file_is_replaced() {
        let ids = scratch("malformed");
        let project = scratch("malformed_project");
        std::fs::create_dir_all(&project).unwrap();
        let first = load_or_create_dev_server_id(&ids, &project);
        for entry in std::fs::read_dir(&ids).unwrap() {
            std::fs::write(entry.unwrap().path(), "not an id").unwrap();
        }
        let second = load_or_create_dev_server_id(&ids, &project);
        assert_ne!(second, first);
        assert_eq!(load_or_create_dev_server_id(&ids, &project), second);
    }
}
