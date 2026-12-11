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

//! `aether_common`: Zero-dependency leaf crate providing deterministic FNV-1a
//! (64-bit and 32-bit) hashing primitives shared across Aether compilers
//! (`compilers/md`, `compilers/jsx`), `core`, `client/web/ssr`, `server`, and
//! `tools`.

#![forbid(unsafe_code)]

pub mod app_policy;
pub mod attributed;
pub mod auth;
pub mod base62;
pub mod collapsing_header;
pub mod constants;
pub mod diagnostic;
pub mod endpoints;
pub mod gestures;
pub mod http_errors;
pub mod i18n_message;
pub mod icons;
pub mod icons_config;
pub mod image_metadata;
pub mod locale_direction;
pub mod mcp_config;
pub mod media;
pub mod notifications;
pub mod number_format;
pub mod offline;
pub mod range_slider;
pub mod relative_list_format;
pub mod route;
pub mod route_url;
pub mod sheet_detents;
pub mod spring;

pub use base62::{hash62_32, hash62_64};
pub use diagnostic::*;
pub use i18n_message::*;
pub use image_metadata::*;

use std::hash::Hasher;

/// Standard 64-bit FNV-1a offset basis (`0xcbf29ce484222325`).
pub const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// Standard 64-bit FNV-1a prime (`0x00000100000001b3`).
pub const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Standard 32-bit FNV-1a offset basis (`0x811c9dc5`).
pub const FNV1A_32_OFFSET_BASIS: u32 = 0x811c_9dc5;

/// Standard 32-bit FNV-1a prime (`0x01000193`).
pub const FNV1A_32_PRIME: u32 = 0x0100_0193;

/// Computes the 64-bit FNV-1a hash of a single byte slice.
#[inline]
pub const fn fnv1a_64(bytes: &[u8]) -> u64 {
    fnv1a_64_slices(&[bytes])
}

/// Computes the 64-bit FNV-1a hash across one or more byte slices sequentially
/// without allocating an intermediate buffer.
///
/// `fnv1a_64_slices(&[a, b])` is bit-for-bit identical to `fnv1a_64(&[a, b].concat())`.
#[inline]
pub const fn fnv1a_64_slices(slices: &[&[u8]]) -> u64 {
    let mut hash = FNV1A_64_OFFSET_BASIS;
    let mut s_idx = 0;
    while s_idx < slices.len() {
        let slice = slices[s_idx];
        let mut b_idx = 0;
        while b_idx < slice.len() {
            hash ^= slice[b_idx] as u64;
            hash = hash.wrapping_mul(FNV1A_64_PRIME);
            b_idx += 1;
        }
        s_idx += 1;
    }
    hash
}

/// Drop-in alias for [`fnv1a_64`] matching `aether_web_ssr::fnv1a_hash_bytes`
/// and `doc_shell::fnv1a_hash_bytes`.
#[inline]
pub const fn fnv1a_hash_bytes(bytes: &[u8]) -> u64 {
    fnv1a_64(bytes)
}

/// Computes the 32-bit FNV-1a hash of a single byte slice (`0x811c9dc5` / `0x01000193`).
#[inline]
pub const fn fnv1a_32(bytes: &[u8]) -> u32 {
    fnv1a_32_slices(&[bytes])
}

/// Computes the 32-bit FNV-1a hash across one or more byte slices sequentially
/// without allocating an intermediate buffer.
#[inline]
pub const fn fnv1a_32_slices(slices: &[&[u8]]) -> u32 {
    let mut hash = FNV1A_32_OFFSET_BASIS;
    let mut s_idx = 0;
    while s_idx < slices.len() {
        let slice = slices[s_idx];
        let mut b_idx = 0;
        while b_idx < slice.len() {
            hash ^= slice[b_idx] as u32;
            hash = hash.wrapping_mul(FNV1A_32_PRIME);
            b_idx += 1;
        }
        s_idx += 1;
    }
    hash
}

/// Formats the 64-bit FNV-1a hash of `bytes` as a 16-character lowercase hex string.
#[inline]
pub fn fnv1a_64_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a_64(bytes))
}

/// Prefix of every layout fingerprint hash ([`lfh`]).
pub const LFH_PREFIX: &str = "lfh_";

/// The layout fingerprint hash (LFH) of `bytes`, a serialized layout: `lfh_` and the Base62
/// 64-bit FNV-1a hash of the bytes ([`base62::hash62_64`]). An LFH names exactly one byte
/// string, so layouts are cached, deduplicated and verified by it: two layouts share an LFH only
/// when their bytes are identical. A page's LFH hashes its serialized `UIScreen` as compiled,
/// before any per-request state; a component subtree's hashes the subtree
/// (`aether_lfh::subtree_lfh`).
#[inline]
pub fn lfh(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(LFH_PREFIX.len() + 11);
    out.push_str(LFH_PREFIX);
    base62::encode_into(fnv1a_64(bytes), &mut out);
    out
}

/// Formats the lower 32 bits of the 64-bit FNV-1a hash of `bytes` as an
/// 8-character lowercase hex string (matching `aether_web_ssr::fnv1a_32_hex`
/// and `bundler.rs` cache-busted asset hashes).
#[inline]
pub fn fnv1a_32_hex(bytes: &[u8]) -> String {
    format!("{:08x}", fnv1a_64(bytes) as u32)
}

/// Native asset delivery: the precompiled `StyleTable` and per-platform
/// `DesignTokens` a mobile client renders with. Each asset names itself: its
/// identity is the hash the bundler embeds (`StyleTable.styles_hash`,
/// `DesignTokens.token_hash`), which is also the version in its file name, so
/// the install-time seed, the server, static hosting and the client core's
/// persisted copies agree by construction.
/// The wire protocol epoch native clients and the server speak, sent as
/// [`native_assets::PROTOCOL_EPOCH_HEADER`] and stamped in
/// `LayoutResponse.protocol_epoch` and `NativeAssetSeed.protocol_epoch`. Bumped
/// by a change a client of the previous epoch would misread rather than ignore.
///
/// - 1: everything before the field.
/// - 2: wire v2. `UINode.style` / `style_switch` at tags 4 / 5 (the v1 `layout_style` /
///   `class_selectors` move to 185 / 186), and native screens carry no v1 style fields: the
///   `StyleTable` is their only style.
pub const PROTOCOL_EPOCH: u32 = 2;

pub mod native_assets {
    /// Request header: the wire protocol epoch the native client speaks
    /// ([`crate::PROTOCOL_EPOCH`]). The server answers a client that reports
    /// another epoch with 426 Upgrade Required.
    pub const PROTOCOL_EPOCH_HEADER: &str = "X-Aether-Protocol-Epoch";
    /// Request header: hash of the `StyleTable` the native client holds.
    pub const STYLES_HASH_HEADER: &str = "X-Aether-Styles-Hash";
    /// Request header: hash of the `DesignTokens` the native client holds.
    pub const TOKENS_HASH_HEADER: &str = "X-Aether-Tokens-Hash";
    /// Request header: hash of the `IconBundle` the native client holds.
    pub const ICONS_HASH_HEADER: &str = "X-Aether-Icons-Hash";
    /// Request header: the native client's platform (`android` or `ios`), which
    /// selects the platform's design tokens.
    pub const PLATFORM_HEADER: &str = "X-Aether-Platform";

    /// Where the bundler writes the token files under `dist/` (and so their
    /// URL path on a static host). Also the default styles directory.
    pub const STYLES_DIR: &str = "_aether/styles";
    /// Where the bundler writes hashed `IconBundle` files under `dist/`.
    pub const ICONS_DIR: &str = "_aether/icons";
    /// The version label of the most recent build's copy of each file.
    pub const LATEST: &str = "latest";

    /// `styles.<version>.pb`: the native `StyleTable`, where `version` is its
    /// `styles_hash` or [`LATEST`].
    pub fn style_table_file_name(version: &str) -> String {
        format!("styles.{version}.pb")
    }

    /// The app's resolved `StyleSheet` (the style linker's input), next to
    /// `styles.latest.pb`. Server-side only: the server links a screen it
    /// compiled itself (JIT) against it. Never sent to clients.
    pub const STYLE_RULES_FILE: &str = "style_rules.latest.pb";

    /// `tokens.<platform>.<version>.pb`: the platform's `DesignTokens`, where
    /// `version` is its `token_hash` or [`LATEST`].
    pub fn tokens_file_name(platform: &str, version: &str) -> String {
        format!("tokens.{platform}.{version}.pb")
    }

    /// `icons.<version>.pb`: the serialized `IconBundle`, where `version` is its
    /// `bundle_hash` or [`LATEST`].
    pub fn icons_bundle_file_name(version: &str) -> String {
        format!("icons.{version}.pb")
    }

    /// `icons.<version>.json`: immutable web fallback dictionary of SVG symbols
    /// for SPA route transitions and runtime `icons.material.include` names.
    pub fn icons_json_file_name(version: &str) -> String {
        format!("icons.{version}.json")
    }
}

/// Incremental 64-bit FNV-1a [`Hasher`] implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fnv1aHasher64 {
    state: u64,
}

impl Default for Fnv1aHasher64 {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1aHasher64 {
    #[inline]
    pub const fn new() -> Self {
        Self { state: FNV1A_64_OFFSET_BASIS }
    }

    #[inline]
    pub const fn update(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.state ^= bytes[i] as u64;
            self.state = self.state.wrapping_mul(FNV1A_64_PRIME);
            i += 1;
        }
    }

    #[inline]
    pub const fn digest(&self) -> u64 {
        self.state
    }
}

impl Hasher for Fnv1aHasher64 {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        self.update(bytes);
    }
}

/// Incremental 32-bit FNV-1a hasher (`0x811c9dc5` / `0x01000193`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fnv1aHasher32 {
    state: u32,
}

impl Default for Fnv1aHasher32 {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1aHasher32 {
    #[inline]
    pub const fn new() -> Self {
        Self { state: FNV1A_32_OFFSET_BASIS }
    }

    #[inline]
    pub const fn update(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.state ^= bytes[i] as u32;
            self.state = self.state.wrapping_mul(FNV1A_32_PRIME);
            i += 1;
        }
    }

    #[inline]
    pub const fn digest(&self) -> u32 {
        self.state
    }
}

pub use base62::{format_node_id, is_compiler_auto_id, node_id_path, node_id_seq, BASE62_CHARS};

/// Fast, deterministic non-cryptographic hasher (64-bit FxHash word multiply)
/// for internal arena and compiler tables keyed by validated internal identifiers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FastHasher {
    hash: u64,
}

const FX_SEED: u64 = 0x517c_c1b7_2722_0a95;

impl FastHasher {
    #[inline]
    pub const fn new() -> Self {
        Self { hash: 0 }
    }

    #[inline]
    fn add_to_hash(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let word = u64::from_ne_bytes(bytes[..8].try_into().unwrap());
            self.add_to_hash(word);
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let word = u32::from_ne_bytes(bytes[..4].try_into().unwrap()) as u64;
            self.add_to_hash(word);
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let word = u16::from_ne_bytes(bytes[..2].try_into().unwrap()) as u64;
            self.add_to_hash(word);
            bytes = &bytes[2..];
        }
        if let Some(&b) = bytes.first() {
            self.add_to_hash(b as u64);
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add_to_hash(i as u64);
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.add_to_hash(i as u64);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add_to_hash(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add_to_hash(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add_to_hash(i as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

/// [`std::hash::BuildHasher`] for [`FastHasher`].
pub type FastBuildHasher = std::hash::BuildHasherDefault<FastHasher>;

/// [`std::collections::HashMap`] backed by [`FastHasher`].
pub type FastHashMap<K, V> = std::collections::HashMap<K, V, FastBuildHasher>;

/// [`std::collections::HashSet`] backed by [`FastHasher`].
pub type FastHashSet<T> = std::collections::HashSet<T, FastBuildHasher>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fast_hash_map_and_set() {
        let mut map: FastHashMap<String, usize> = FastHashMap::default();
        for i in 0..1000 {
            map.insert(format!("row:{i}"), i);
        }
        assert_eq!(map.len(), 1000);
        assert_eq!(map.get("row:0"), Some(&0));
        assert_eq!(map.get("row:999"), Some(&999));
        assert_eq!(map.get("row:1000"), None);

        let mut set: FastHashSet<&str> = FastHashSet::default();
        set.insert("row:1");
        set.insert("row:42");
        assert!(set.contains("row:1"));
        assert!(!set.contains("row:2"));
    }

    #[test]
    fn test_fnv1a_64_official_vectors() {
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
        assert_eq!(fnv1a_hash_bytes(b"foobar"), fnv1a_64(b"foobar"));
    }

    #[test]
    fn test_fnv1a_32_official_vectors() {
        assert_eq!(fnv1a_32(b""), 0x811c_9dc5);
        assert_eq!(fnv1a_32(b"a"), 0xe40c_292c);
        assert_eq!(fnv1a_32(b"foobar"), 0xbf9c_f968);
    }

    #[test]
    fn test_multi_slice_and_incremental_hasher_match_concatenated_slice() {
        let part_a = b"flowchart TD\n  A --> B";
        let part_b = b"dark";
        let combined = [part_a.as_slice(), part_b.as_slice()].concat();

        assert_eq!(fnv1a_64_slices(&[part_a, part_b]), fnv1a_64(&combined));
        assert_eq!(fnv1a_32_slices(&[part_a, part_b]), fnv1a_32(&combined));

        let mut hasher = Fnv1aHasher64::new();
        hasher.write(part_a);
        hasher.write(part_b);
        assert_eq!(hasher.finish(), fnv1a_64(&combined));

        let mut hasher32 = Fnv1aHasher32::new();
        hasher32.update(part_a);
        hasher32.update(part_b);
        assert_eq!(hasher32.digest(), fnv1a_32(&combined));
    }

    #[test]
    fn test_hex_formatting_helpers() {
        assert_eq!(fnv1a_64_hex(b"foobar"), "85944171f73967e8");
        assert_eq!(fnv1a_32_hex(b"foobar"), "f73967e8");
    }
}
