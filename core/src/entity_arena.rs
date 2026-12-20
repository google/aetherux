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

// core/src/entity_arena.rs
// Zero-Copy Global Entity Memory Arena, Inverted Dependency Index, and RFC 6902 Router for AetherUX

use crate::layout_rust_proto as proto;
pub use ::protobuf::{Parse as _, Serialize as _};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{compiler_fence, AtomicU32, Ordering};
use std::sync::RwLock;

lazy_static::lazy_static! {
    /// The host app's arena, shared by its screens.
    ///
    /// A store that renders another origin's app (an origin session, an MCP
    /// App guest) never reads or writes it; it has an arena of its own
    /// ([`crate::StateStore::entity_arena`]).
    pub static ref GLOBAL_ENTITY_ARENA: RwLock<EntityArena> = RwLock::new(EntityArena::new());
    /// The arenas stores own ([`new_private_arena`]), for the sweeps that
    /// cover every arena (memory pressure). Dead entries are dropped as they
    /// are met.
    static ref PRIVATE_ENTITY_ARENAS: std::sync::Mutex<Vec<std::sync::Weak<RwLock<EntityArena>>>> =
        std::sync::Mutex::new(Vec::new());
}

/// The arena a store uses, owned ([`crate::StateStore::entity_arena_handle`]).
#[derive(Clone)]
pub(crate) enum ArenaHandle {
    /// [`GLOBAL_ENTITY_ARENA`].
    Host,
    /// A store's own arena ([`new_private_arena`]).
    Private(std::sync::Arc<RwLock<EntityArena>>),
}

impl ArenaHandle {
    pub(crate) fn lock(&self) -> &RwLock<EntityArena> {
        match self {
            ArenaHandle::Host => &GLOBAL_ENTITY_ARENA,
            ArenaHandle::Private(arena) => arena,
        }
    }
}

/// An arena for one store: an origin session's or an MCP App guest's. Nothing
/// in it is visible from the host's arena or from another store's.
pub(crate) fn new_private_arena() -> std::sync::Arc<RwLock<EntityArena>> {
    let arena = std::sync::Arc::new(RwLock::new(EntityArena::new()));
    let mut all = PRIVATE_ENTITY_ARENAS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|weak| weak.strong_count() > 0);
    all.push(std::sync::Arc::downgrade(&arena));
    arena
}

/// Runs `f` on every live private arena ([`new_private_arena`]).
pub(crate) fn for_each_private_arena(mut f: impl FnMut(&mut EntityArena)) {
    let live: Vec<std::sync::Arc<RwLock<EntityArena>>> = {
        let mut all = PRIVATE_ENTITY_ARENAS.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|weak| weak.strong_count() > 0);
        all.iter().filter_map(std::sync::Weak::upgrade).collect()
    };
    for arena in live {
        f(&mut arena.write().unwrap_or_else(|e| e.into_inner()));
    }
}

/// Fixed-size 32-byte C-ABI descriptor for zero-copy memory-mapped JNI / Swift buffer reads.
///
/// # ABI contract
///
/// The slab of these structs is handed to Java as a `DirectByteBuffer` (see
/// `nativeEntityArenaGetDirectBuffer`) and to Swift as a raw pointer, so the
/// size (32 bytes) and every field offset are part of a cross-language
/// contract. They are:
///
/// | offset | size | field           |
/// |--------|------|-----------------|
/// | 0      | 8    | `key_hash`      |
/// | 8      | 4    | `version`       |
/// | 12     | 4    | `flags`         |
/// | 16     | 4    | `field_count`   |
/// | 20     | 4    | `seq`           |
/// | 24     | 8    | `updated_at_ms` |
///
/// Changing any of them requires changing `EntityDescriptor.kt` on Android and
/// the Swift reader in lockstep. `test_descriptor_abi_layout_is_frozen` pins
/// this down on the Rust side.
///
/// # Slot ownership
///
/// The slab is an open-addressed hash table keyed by `key_hash`:
///
/// * A deleted or evicted entity leaves a tombstone: its `key_hash` with `DESCRIPTOR_FLAG_DELETED`
///   set. Re-inserting the same key revives that slot; a different key may later reuse it, which
///   changes `key_hash` (under the seqlock, like any write). Hosts must therefore match on
///   `key_hash` and treat a cached slot index as a hint.
/// * At most one slot carries a given `key_hash` (barring 64-bit collisions).
/// * When tombstones accumulate or live entries outgrow the slab, it is rebuilt: descriptors move
///   and the capacity may grow (the address never changes). Every rebuild bumps
///   [`EntityArena::get_slab_generation`], which hosts poll to re-fetch their buffer view.
/// * A live descriptor is never overwritten. At `MAX_SLAB_CAPACITY` a new key that finds no free
///   slot gets no descriptor (its record still lives in the arena).
///
/// # Concurrency
///
/// Hosts read this memory with no lock, concurrently with Rust writers holding
/// the `GLOBAL_ENTITY_ARENA` `RwLock` that those hosts know nothing about.
/// `seq` is the sequence counter of a per-slot seqlock that makes such reads
/// detectable rather than silently torn:
///
/// * `seq` is **even** when the slot is at rest and its payload is coherent.
/// * `seq` is **odd** while a writer is mid-update; the payload must not be trusted.
/// * `seq` only ever increases (modulo `u32` wraparound). It is never reset, not even by
///   [`EntityArena::reinit_slab`], because a reader that sampled a counter before a reinit must
///   still see it change afterwards.
///
/// A reader therefore loads `seq`, retries if it is odd, reads the payload,
/// reloads `seq`, and retries if it differs. All writes go through
/// [`EntityArena::store_descriptor`], which is the only place in this crate
/// allowed to touch a descriptor.
///
/// `seq` deliberately stays a plain `u32` rather than an `AtomicU32`: the
/// struct must remain POD (`Copy` + `Default`) so the slab can be bulk-built
/// and bulk-cleared. Atomicity is reintroduced at the point of use by
/// reinterpreting the field as an `AtomicU32`, which is guaranteed to have the
/// same size, alignment, and representation as `u32`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CEntityDescriptor {
    /// FNV-1a 64-bit hash of the entity key, or `0` for an empty slot.
    pub key_hash: u64,
    /// Truncated `EntityRecord::version`, bumped on every mutation.
    pub version: u32,
    /// Bit 0 (`DESCRIPTOR_FLAG_DELETED`) marks a deleted entity.
    pub flags: u32,
    /// Number of string fields on the record.
    pub field_count: u32,
    /// Seqlock sequence counter. Even = stable, odd = write in progress.
    /// See the type-level docs for the full protocol.
    pub seq: u32,
    /// Wall-clock millis of the last mutation.
    pub updated_at_ms: u64,
}

/// `CEntityDescriptor::flags` bit marking a slot whose entity was deleted.
pub const DESCRIPTOR_FLAG_DELETED: u32 = 1;

/// Zero-copy lazy reference to an entity's `entity_properties` map inside a UPB-backed
/// `StateDelta` arena. Avoids eagerly allocating `HashMap<String, String>` and
/// `HashMap<String, EvaluatedValue>` for off-screen entities during initial hydration or paging;
/// fields are decoded from the UPB arena only when a visible node or JS/CEL expression reads them.
#[derive(Clone)]
pub struct LazyEntityProps {
    pub(crate) delta: std::sync::Arc<proto::StateDelta>,
    pub(crate) op_index: usize,
    pub(crate) cached_typed:
        std::sync::OnceLock<std::sync::Arc<HashMap<String, crate::ast_evaluator::EvaluatedValue>>>,
}

impl std::fmt::Debug for LazyEntityProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyEntityProps").field("op_index", &self.op_index).finish()
    }
}

impl LazyEntityProps {
    #[inline]
    pub fn new(delta: std::sync::Arc<proto::StateDelta>, op_index: usize) -> Self {
        Self { delta, op_index, cached_typed: std::sync::OnceLock::new() }
    }

    #[inline]
    pub(crate) fn op_view(&self) -> Option<::layout_rust_proto::StatePatchOperationView<'_>> {
        self.delta.operations().get(self.op_index)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.op_view().map_or(0, |op| op.entity_properties().len())
    }

    #[inline]
    pub fn field_value(&self, field: &str) -> Option<crate::ast_evaluator::EvaluatedValue> {
        if let Some(map) = self.cached_typed.get() {
            return map.get(field).cloned();
        }
        let op = self.op_view()?;
        let val = op.entity_properties().get(field)?;
        Some(literal_value_to_evaluated(&val))
    }

    #[inline]
    pub fn get_field_str(&self, field: &str) -> Option<String> {
        self.field_value(field).map(|v| v.to_state_string())
    }

    pub fn typed_map(&self) -> &HashMap<String, crate::ast_evaluator::EvaluatedValue> {
        self.cached_typed
            .get_or_init(|| {
                let mut map = HashMap::new();
                if let Some(op) = self.op_view() {
                    let props = op.entity_properties();
                    map.reserve(props.len());
                    for (k, v) in props {
                        map.insert(k.to_string(), literal_value_to_evaluated(&v));
                    }
                }
                std::sync::Arc::new(map)
            })
            .as_ref()
    }
}

/// In-memory normalized entity record with binary Protobuf payload, field map, and sequence
/// version.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityRecord {
    pub id: String,
    pub entity_type: String,
    pub proto_bytes: Vec<u8>,
    pub fields: HashMap<String, String>,
    /// The typed value of each field that arrived as a protobuf `LiteralValue`
    /// (entity patch ops). `fields` keeps the string form for the FFI; readers
    /// that need the value ([`Self::field_value`]) use this entry, so a string
    /// field such as `"007"` is never re-inferred as a number. A field written
    /// through the string API has no entry here and is decoded from its text.
    #[serde(skip)]
    pub typed_fields: HashMap<String, crate::ast_evaluator::EvaluatedValue>,
    /// Optional zero-copy UPB reference populated when an entity arrives via
    /// `apply_patch_op_from_arc` and has not yet been mutated in-place.
    #[serde(skip)]
    pub lazy_props: Option<LazyEntityProps>,
    /// Full name of the registered message (`crate::proto_schema`) that
    /// `proto_bytes` holds, when the record is *wire-backed*: its fields are
    /// read from `proto_bytes` by name, beneath any `fields` overlay (writes).
    /// Empty when `proto_bytes` is opaque to the core.
    #[serde(default)]
    pub proto_type: String,
    /// `proto_bytes` decoded through `proto_type`'s schema, filled on first
    /// whole-record read and reset whenever either changes ([`Self::set_wire`]).
    #[serde(skip)]
    pub(crate) wire_cache:
        std::sync::OnceLock<std::sync::Arc<HashMap<String, crate::ast_evaluator::EvaluatedValue>>>,
    pub version: u64,
    pub updated_at_ms: u64,
}

impl EntityRecord {
    pub fn new(entity_type: String, id: String) -> Self {
        Self {
            id,
            entity_type,
            proto_bytes: Vec::new(),
            fields: HashMap::new(),
            typed_fields: HashMap::new(),
            lazy_props: None,
            proto_type: String::new(),
            wire_cache: std::sync::OnceLock::new(),
            version: 1,
            updated_at_ms: 0,
        }
    }

    /// Whether the record's fields are read from `proto_bytes` (see
    /// [`Self::proto_type`]).
    #[inline]
    pub fn is_wire_backed(&self) -> bool {
        !self.proto_type.is_empty()
    }

    /// Makes the record wire-backed by `proto_type`'s message in `bytes`.
    /// Leaves the `fields` overlay alone; callers decide what it shadows.
    pub fn set_wire(&mut self, bytes: Vec<u8>, proto_type: &str) {
        self.proto_bytes = bytes;
        self.proto_type.clear();
        self.proto_type.push_str(proto_type);
        self.wire_cache = std::sync::OnceLock::new();
    }

    /// The registered schema of a wire-backed record's message.
    fn wire_schema(&self) -> Option<std::sync::Arc<crate::proto_schema::MessageSchema>> {
        if !self.is_wire_backed() {
            return None;
        }
        let schema = crate::proto_schema::message(&self.proto_type);
        if schema.is_none() {
            aether_warn!(
                "[EntityArena] '{}:{}' is backed by unregistered message '{}'",
                self.entity_type,
                self.id,
                self.proto_type
            );
        }
        schema
    }

    /// Every field of a wire-backed record's message, decoded once per message.
    /// A message that fails to decode reads as having no fields.
    pub(crate) fn wire_map(
        &self,
    ) -> Option<&HashMap<String, crate::ast_evaluator::EvaluatedValue>> {
        if !self.is_wire_backed() {
            return None;
        }
        let map = self.wire_cache.get_or_init(|| {
            let decoded = self.wire_schema().map(|schema| {
                crate::proto_wire::decode_object(&schema, &self.proto_bytes).unwrap_or_else(|e| {
                    aether_warn!(
                        "[EntityArena] Cannot decode '{}:{}' as '{}': {}",
                        self.entity_type,
                        self.id,
                        self.proto_type,
                        e
                    );
                    HashMap::new()
                })
            });
            std::sync::Arc::new(decoded.unwrap_or_default())
        });
        Some(map.as_ref())
    }

    /// Field `field` (proto or JSON name) of a wire-backed record's message,
    /// read without decoding the other fields unless they already are.
    fn wire_field(&self, field: &str) -> Option<crate::ast_evaluator::EvaluatedValue> {
        if !self.is_wire_backed() {
            return None;
        }
        if let Some(map) = self.wire_cache.get() {
            if let Some(v) = map.get(field) {
                return Some(v.clone());
            }
            // A JSON name: the cache is keyed by proto name.
            let schema = self.wire_schema()?;
            return map.get(&schema.field_by_name(field)?.name).cloned();
        }
        let schema = self.wire_schema()?;
        crate::proto_wire::decode_field(&schema, &self.proto_bytes, field).unwrap_or_else(|e| {
            aether_warn!(
                "[EntityArena] Cannot read '{}' of '{}:{}': {}",
                field,
                self.entity_type,
                self.id,
                e
            );
            None
        })
    }

    /// The typed fields beneath the `fields` overlay: the lazy entity-property
    /// view or, for a wire-backed record, its decoded message.
    fn base_typed_map(&self) -> Option<&HashMap<String, crate::ast_evaluator::EvaluatedValue>> {
        match &self.lazy_props {
            Some(lazy) => Some(lazy.typed_map()),
            None => self.wire_map(),
        }
    }

    /// Moves a wire-backed record's fields into the `fields` overlay (each
    /// field the overlay does not already hold) and stops reading from
    /// `proto_bytes`, which are kept as the host last sent them. Needed before
    /// removing a field, which the overlay cannot express over the message.
    pub fn materialize_wire_in_place(&mut self) {
        if !self.is_wire_backed() {
            return;
        }
        if let Some(map) = self.wire_map().cloned() {
            self.fields.reserve(map.len());
            self.typed_fields.reserve(map.len());
            for (k, v) in map {
                if !self.fields.contains_key(&k) {
                    self.fields.insert(k.clone(), v.to_state_string());
                    self.typed_fields.insert(k, v);
                }
            }
        }
        self.proto_type.clear();
        self.wire_cache = std::sync::OnceLock::new();
    }

    /// A wire-backed record's message with the `fields` overlay written into
    /// it ([`crate::proto_wire::merge_object`]): what a host stores back after
    /// the core edited the record. `None` for a record that is not
    /// wire-backed, or when an overlay field does not fit the schema.
    pub fn encoded_proto(&self) -> Option<Vec<u8>> {
        let schema = self.wire_schema()?;
        if self.fields.is_empty() {
            return Some(self.proto_bytes.clone());
        }
        let overlay: HashMap<String, crate::ast_evaluator::EvaluatedValue> = self
            .fields
            .keys()
            .filter(|k| schema.field_by_name(k).is_some())
            .filter_map(|k| self.field_value(k).map(|v| (k.clone(), v)))
            .collect();
        match crate::proto_wire::merge_object(&schema, &self.proto_bytes, &overlay) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                aether_warn!(
                    "[EntityArena] Cannot encode '{}:{}' as '{}': {}",
                    self.entity_type,
                    self.id,
                    self.proto_type,
                    e
                );
                None
            }
        }
    }

    /// Removes `field` from the overlay and, for a wire-backed record whose
    /// message has the field, clears it in `proto_bytes` too (it then reads as
    /// its default, or as unset when it has presence). A lazy property view
    /// must be materialized first. Falls back to
    /// [`Self::materialize_wire_in_place`] if the message cannot be rewritten.
    pub fn remove_field(&mut self, field: &str) {
        self.fields.remove(field);
        self.typed_fields.remove(field);
        let Some(schema) = self.wire_schema() else {
            return;
        };
        if schema.field_by_name(field).is_none() {
            return;
        }
        match crate::proto_wire::set_path(
            &schema,
            &self.proto_bytes,
            field,
            &crate::ast_evaluator::EvaluatedValue::Null,
        ) {
            Ok(bytes) => {
                self.proto_bytes = bytes;
                self.wire_cache = std::sync::OnceLock::new();
            }
            Err(e) => {
                aether_warn!(
                    "[EntityArena] Cannot clear '{}' of '{}:{}': {}",
                    field,
                    self.entity_type,
                    self.id,
                    e
                );
                self.materialize_wire_in_place();
                self.fields.remove(field);
                self.typed_fields.remove(field);
            }
        }
    }

    pub fn format_key(entity_type: &str, id: &str) -> String {
        format!("{}:{}", entity_type, id)
    }

    pub fn key(&self) -> String {
        Self::format_key(&self.entity_type, &self.id)
    }

    #[inline]
    pub fn field_count(&self) -> usize {
        match (self.lazy_props.as_ref(), self.fields.is_empty()) {
            (Some(lazy), true) => lazy.len(),
            (Some(lazy), false) => {
                let mut count = self.fields.len();
                for k in lazy.typed_map().keys() {
                    if !self.fields.contains_key(k) {
                        count += 1;
                    }
                }
                count
            }
            (None, _) if self.is_wire_backed() => {
                // Counted off the tags, so updating the descriptor never
                // decodes the message.
                let names: Vec<String> = match self.wire_cache.get() {
                    Some(map) => map.keys().cloned().collect(),
                    None => self
                        .wire_schema()
                        .and_then(|schema| {
                            crate::proto_wire::object_key_names(&schema, &self.proto_bytes).ok()
                        })
                        .unwrap_or_default(),
                };
                self.fields.len() + names.iter().filter(|k| !self.fields.contains_key(*k)).count()
            }
            (None, _) => self.fields.len(),
        }
    }

    /// Materializes `lazy_props` into `fields` and `typed_fields` before an in-place mutation.
    pub fn materialize_lazy_in_place(&mut self) {
        if let Some(lazy) = self.lazy_props.take() {
            let map = lazy.typed_map();
            self.fields.reserve(map.len());
            self.typed_fields.reserve(map.len());
            for (k, v) in map {
                if !self.fields.contains_key(k) {
                    self.fields.insert(k.clone(), v.to_state_string());
                    self.typed_fields.insert(k.clone(), v.clone());
                }
            }
        }
    }

    /// The typed value of `field`: the protobuf-typed value when it arrived as
    /// one, else its string form decoded with `decode_state_value`; beneath
    /// the overlay, the lazy entity-property view or the wire-backed message.
    pub fn field_value(&self, field: &str) -> Option<crate::ast_evaluator::EvaluatedValue> {
        if let Some(v) = self.typed_fields.get(field) {
            return Some(v.clone());
        }
        if let Some(v) = self.fields.get(field) {
            return Some(crate::ast_evaluator::decode_state_value(v.clone()));
        }
        match &self.lazy_props {
            Some(lazy) => lazy.field_value(field),
            None => self.wire_field(field),
        }
    }

    /// Every field as its typed value (see [`Self::field_value`]).
    pub fn typed_field_map(&self) -> HashMap<String, crate::ast_evaluator::EvaluatedValue> {
        if self.fields.is_empty() {
            if let Some(base) = self.base_typed_map() {
                return base.clone();
            }
        }
        let mut map = self.base_typed_map().cloned().unwrap_or_default();
        for (k, v) in &self.fields {
            let value = self
                .typed_fields
                .get(k)
                .cloned()
                .unwrap_or_else(|| crate::ast_evaluator::decode_state_value(v.clone()));
            map.insert(k.clone(), value);
        }
        map
    }

    #[inline]
    pub fn estimated_bytes(&self) -> usize {
        // `fields` may be an overlay on top of `lazy_props` (PatchEntities merges no longer
        // materialize), so count lazy entries that are not shadowed by an overlay field.
        let lazy_bytes = self.lazy_props.as_ref().map_or(0, |l| {
            let shadowed = self.fields.keys().filter(|k| l.typed_map().contains_key(*k)).count();
            l.len().saturating_sub(shadowed) * 48
        });
        let overlay_bytes = self.fields.iter().map(|(k, v)| k.len() + v.len() + 32).sum::<usize>();
        // A decoded wire-backed message, counted like lazy entries.
        let wire_cache_bytes = self.wire_cache.get().map_or(0, |m| m.len() * 48);
        self.id.len()
            + self.entity_type.len()
            + self.proto_bytes.len()
            + lazy_bytes
            + overlay_bytes
            + wire_cache_bytes
    }
}

/// Ordered entity collection record with cursor-based pagination state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntitySetRecord {
    pub set_id: String,
    pub item_ids: Vec<String>,
    pub next_page_token: String,
    pub is_loading: bool,
    pub has_more: bool,
    pub total_count: u64,
    pub resource_id: String,
    pub version: u64,
}

impl EntitySetRecord {
    pub fn new(set_id: String) -> Self {
        Self {
            set_id,
            item_ids: Vec::new(),
            next_page_token: String::new(),
            is_loading: false,
            has_more: false,
            total_count: 0,
            resource_id: String::new(),
            version: 1,
        }
    }
}

/// Rollback mutation entry for capturing pre-mutation snapshots.
#[derive(Debug, Clone)]
pub enum RollbackEntry {
    EntityPrevious { key: String, previous: Option<EntityRecord> },
    SetPrevious { set_id: String, previous: Option<EntitySetRecord> },
    StatePrevious { key: String, previous: Option<String> },
}

/// In-memory LIFO rollback frame indexed by rollback_id.
#[derive(Debug, Clone)]
pub struct RollbackFrame {
    pub rollback_id: String,
    pub entries: Vec<RollbackEntry>,
    pub created_at_ms: u64,
}

/// Deterministic LIFO rollback stack for optimistic mutations.
#[derive(Debug, Default)]
pub struct RollbackStack {
    pub(crate) frames: HashMap<String, RollbackFrame>,
    pub(crate) order: Vec<String>,
    /// Frames renamed for an offline-queued action ([`Self::rename_frame`]): the depth bound
    /// never evicts them, since the queue (at most 200 actions) commits or rolls each one back
    /// when the server answers (STATE_SEMANTICS.md §6a).
    pub(crate) retained: HashSet<String>,
}

impl RollbackStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes `entries` under `rollback_id`. If a frame for `rollback_id` already exists, the
    /// entries are merged into it: the earliest captured snapshot for each entity key, set id,
    /// or state key wins, so rolling back restores the state from before the *first* mutation
    /// tagged with that id (STATE_SEMANTICS §4). Duplicate keys within `entries` are also
    /// collapsed to their first occurrence.
    pub fn push_frame(&mut self, rollback_id: String, entries: Vec<RollbackEntry>) {
        if let Some(frame) = self.frames.get_mut(&rollback_id) {
            for entry in entries {
                if !frame.entries.iter().any(|e| Self::same_target(e, &entry)) {
                    frame.entries.push(entry);
                }
            }
            return;
        }
        // Bound rollback stack depth to MAX_ENTITY_ROLLBACK_FRAMES (16 frames), evicting the
        // oldest frame that no offline-queued action holds.
        while self.order.len().saturating_sub(self.retained.len())
            >= crate::constants::MAX_ENTITY_ROLLBACK_FRAMES
        {
            let Some(pos) = self.order.iter().position(|id| !self.retained.contains(id)) else {
                break;
            };
            let oldest_id = self.order.remove(pos);
            self.frames.remove(&oldest_id);
        }
        let mut deduped: Vec<RollbackEntry> = Vec::with_capacity(entries.len());
        for entry in entries {
            if !deduped.iter().any(|e| Self::same_target(e, &entry)) {
                deduped.push(entry);
            }
        }
        let frame =
            RollbackFrame { rollback_id: rollback_id.clone(), entries: deduped, created_at_ms: 0 };
        self.frames.insert(rollback_id.clone(), frame);
        self.order.push(rollback_id);
    }

    pub(crate) fn same_target(a: &RollbackEntry, b: &RollbackEntry) -> bool {
        match (a, b) {
            (
                RollbackEntry::EntityPrevious { key: ka, .. },
                RollbackEntry::EntityPrevious { key: kb, .. },
            ) => ka == kb,
            (
                RollbackEntry::SetPrevious { set_id: sa, .. },
                RollbackEntry::SetPrevious { set_id: sb, .. },
            ) => sa == sb,
            (
                RollbackEntry::StatePrevious { key: ka, .. },
                RollbackEntry::StatePrevious { key: kb, .. },
            ) => ka == kb,
            _ => false,
        }
    }

    pub fn pop_frame(&mut self, rollback_id: &str) -> Option<RollbackFrame> {
        if let Some(pos) = self.order.iter().rposition(|id| id == rollback_id) {
            self.order.remove(pos);
        }
        self.retained.remove(rollback_id);
        self.frames.remove(rollback_id)
    }

    /// Moves the pending frame `from` to the id `to`, keeping its place in push order, and keeps
    /// it from eviction until it is committed or rolled back. An offline-queued action renames
    /// its compiled `rollback_id` to one unique to the queued request, so a second dispatch of
    /// the same action starts a frame of its own and each reply settles only its own edit
    /// (STATE_SEMANTICS.md §6a). `false`, changing nothing, when `from` has no frame, `to` is
    /// empty or already names one.
    pub fn rename_frame(&mut self, from: &str, to: &str) -> bool {
        if to.is_empty() || from == to || self.frames.contains_key(to) {
            return false;
        }
        let Some(mut frame) = self.frames.remove(from) else {
            return false;
        };
        frame.rollback_id = to.to_string();
        self.frames.insert(to.to_string(), frame);
        if let Some(slot) = self.order.iter_mut().rfind(|id| id.as_str() == from) {
            *slot = to.to_string();
        }
        self.retained.remove(from);
        self.retained.insert(to.to_string());
        true
    }

    pub fn commit(&mut self, rollback_id: &str) -> bool {
        self.pop_frame(rollback_id).is_some()
    }

    /// Whether any pending frame captured `key`.
    #[inline]
    pub fn has_entity(&self, key: &str) -> bool {
        if self.frames.is_empty() {
            return false;
        }
        self.frames.values().any(|f| {
            f.entries
                .iter()
                .any(|e| matches!(e, RollbackEntry::EntityPrevious { key: k, .. } if k == key))
        })
    }

    /// The pending frames that captured `key`, oldest first: their ids, in
    /// push order. The first one's snapshot is the entity as it was before
    /// every pending optimistic write.
    pub(crate) fn frame_ids_with_entity(&self, key: &str) -> Vec<String> {
        self.order
            .iter()
            .filter(|id| {
                self.frames.get(id.as_str()).is_some_and(|f| {
                    f.entries.iter().any(
                        |e| matches!(e, RollbackEntry::EntityPrevious { key: k, .. } if k == key),
                    )
                })
            })
            .cloned()
            .collect()
    }

    /// The snapshot frame `rollback_id` holds for `key`, if it captured it.
    pub(crate) fn entity_snapshot_mut(
        &mut self,
        rollback_id: &str,
        key: &str,
    ) -> Option<&mut Option<EntityRecord>> {
        self.frames.get_mut(rollback_id)?.entries.iter_mut().find_map(|e| match e {
            RollbackEntry::EntityPrevious { key: k, previous } if k == key => Some(previous),
            _ => None,
        })
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.order.clear();
        self.retained.clear();
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// Default number of entity descriptors in the adaptive zero-copy slab (2,048 * 32 bytes = 64KB).
pub const DEFAULT_SLAB_CAPACITY: usize = 2048;
pub const MIN_SLAB_CAPACITY: usize = 256; // 8 KB
pub const MAX_SLAB_CAPACITY: usize = 65536; // 2 MB

pub type HostEntityDeltaCallback = Box<dyn Fn(&[u8]) + Send + Sync>;
pub type HostEntityFinalizeCallback = Box<dyn Fn(&str, bool) + Send + Sync>;

/// Interned numeric identifier for an `EntitySet` within [`EntityArena`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetId(pub u32);

/// Compact inline set of [`SetId`]s for an entity in [`EntityArena::entity_to_sets`].
///
/// Stores up to two set memberships inline without heap allocation (covering >99% of
/// entities), spilling to a `Vec<SetId>` only when an entity belongs to 3+ sets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SmallSetIds {
    #[default]
    Empty,
    One(SetId),
    Two(SetId, SetId),
    Many(Vec<SetId>),
}

impl SmallSetIds {
    #[inline]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    #[inline]
    pub fn insert(&mut self, id: SetId) -> bool {
        match self {
            Self::Empty => {
                *self = Self::One(id);
                true
            }
            Self::One(a) => {
                if *a == id {
                    false
                } else {
                    *self = Self::Two(*a, id);
                    true
                }
            }
            Self::Two(a, b) => {
                if *a == id || *b == id {
                    false
                } else {
                    *self = Self::Many(vec![*a, *b, id]);
                    true
                }
            }
            Self::Many(vec) => {
                if vec.contains(&id) {
                    false
                } else {
                    vec.push(id);
                    true
                }
            }
        }
    }

    #[inline]
    pub fn remove(&mut self, id: SetId) -> bool {
        match self {
            Self::Empty => false,
            Self::One(a) => {
                if *a == id {
                    *self = Self::Empty;
                    true
                } else {
                    false
                }
            }
            Self::Two(a, b) => {
                if *a == id {
                    *self = Self::One(*b);
                    true
                } else if *b == id {
                    *self = Self::One(*a);
                    true
                } else {
                    false
                }
            }
            Self::Many(vec) => {
                if let Some(pos) = vec.iter().position(|&x| x == id) {
                    vec.swap_remove(pos);
                    if vec.len() == 2 {
                        *self = Self::Two(vec[0], vec[1]);
                    }
                    true
                } else {
                    false
                }
            }
        }
    }

    #[inline]
    pub fn for_each(&self, mut f: impl FnMut(SetId)) {
        match self {
            Self::Empty => {}
            Self::One(a) => f(*a),
            Self::Two(a, b) => {
                f(*a);
                f(*b);
            }
            Self::Many(vec) => {
                for &id in vec {
                    f(id);
                }
            }
        }
    }
}

/// Centralized Global Entity Memory Arena.
pub struct EntityArena {
    pub(crate) records: aether_common::FastHashMap<String, EntityRecord>,
    pub(crate) sets: aether_common::FastHashMap<String, EntitySetRecord>,
    pub(crate) entity_to_sets: aether_common::FastHashMap<String, SmallSetIds>,
    pub(crate) set_name_to_id: aether_common::FastHashMap<String, SetId>,
    pub(crate) set_id_to_name: Vec<String>,
    pub(crate) descriptors: std::pin::Pin<Box<[CEntityDescriptor]>>,
    pub(crate) slab_capacity: usize,
    /// Where each key's descriptor lives. Authoritative: every live
    /// (non-tombstoned) descriptor in `0..slab_capacity` has exactly one entry
    /// here, and every entry names a live descriptor carrying its key's hash.
    pub(crate) key_to_descriptor_idx: aether_common::FastHashMap<String, usize>,
    /// Live descriptors in `0..slab_capacity` (equals `key_to_descriptor_idx.len()`).
    pub(crate) slab_live: usize,
    /// Tombstoned (`DESCRIPTOR_FLAG_DELETED`) descriptors in `0..slab_capacity`.
    pub(crate) slab_tombstones: usize,
    /// Bumped every time the slab is rebuilt ([`Self::reinit_slab`], automatic
    /// compaction or growth), i.e. whenever descriptors may move between slots
    /// or `slab_capacity` (and so the host-visible buffer length) may change.
    pub(crate) slab_generation: u64,
    /// Descriptor placements skipped because the slab was full at
    /// `MAX_SLAB_CAPACITY` (counted per attempt). The records still live in
    /// `records`.
    pub(crate) descriptor_overflow_count: u64,
    /// Longest probe sequence any slot search has walked (test diagnostics).
    #[cfg(test)]
    pub(crate) max_probe_len: usize,
    pub(crate) subscribers: HashMap<String, HashSet<String>>,
    pub(crate) rollback_stack: RollbackStack,
    /// Set while an optimistic mutation's own delta is applied
    /// ([`Self::apply_optimistic_mutation`]): those writes are the pending
    /// edit, not server data to rebase it onto.
    pub(crate) applying_optimistic: bool,
    pub(crate) host_delta_callback: Option<HostEntityDeltaCallback>,
    pub(crate) host_finalize_callback: Option<HostEntityFinalizeCallback>,
    pub(crate) max_bytes: usize,
    pub(crate) eviction_count: u64,
    pub(crate) mutation_epoch: u64,
    pub(crate) last_ingested_delta: Option<std::sync::Arc<proto::StateDelta>>,
    pub(crate) last_ingested_epoch: u64,
    pub(crate) last_ingested_dirty_sets: Vec<String>,
    pub(crate) last_ingested_op_count: u32,
}

impl Default for EntityArena {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityArena {
    pub fn new() -> Self {
        Self {
            records: aether_common::FastHashMap::default(),
            sets: aether_common::FastHashMap::default(),
            entity_to_sets: aether_common::FastHashMap::default(),
            set_name_to_id: aether_common::FastHashMap::default(),
            set_id_to_name: Vec::new(),
            descriptors: Self::alloc_zeroed_slab(),
            slab_capacity: DEFAULT_SLAB_CAPACITY,
            key_to_descriptor_idx: aether_common::FastHashMap::default(),
            slab_live: 0,
            slab_tombstones: 0,
            slab_generation: 0,
            descriptor_overflow_count: 0,
            #[cfg(test)]
            max_probe_len: 0,
            subscribers: HashMap::new(),
            rollback_stack: RollbackStack::new(),
            applying_optimistic: false,
            host_delta_callback: None,
            host_finalize_callback: None,
            max_bytes: crate::constants::DEFAULT_ENTITY_ARENA_MAX_BYTES,
            eviction_count: 0,
            mutation_epoch: 0,
            last_ingested_delta: None,
            last_ingested_epoch: 0,
            last_ingested_dirty_sets: Vec::new(),
            last_ingested_op_count: 0,
        }
    }

    #[inline]
    pub fn reserve_entities(&mut self, additional: usize) {
        if self.records.capacity() < additional {
            let extra = additional.saturating_sub(self.records.len());
            self.records.reserve(extra);
            self.key_to_descriptor_idx.reserve(extra);
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        self.records.values().map(|r| r.estimated_bytes()).sum()
    }

    /// Allocates the descriptor slab at its full `MAX_SLAB_CAPACITY` (2 MB),
    /// so its address never changes when the slab grows and host views of it
    /// never dangle, while committing only the pages that are written.
    ///
    /// The memory comes from the allocator's zeroed path (`calloc`), which for
    /// an allocation this size maps fresh zero pages without touching them.
    /// Only the slots in `0..slab_capacity` are ever written (64 KB at the
    /// default capacity), so only those pages count toward RSS/PSS. Building
    /// the slab with `vec![CEntityDescriptor::default(); n]` instead would
    /// write all 2 MB up front: `vec!` only takes the zeroed path for
    /// primitive element types.
    pub(crate) fn alloc_zeroed_slab() -> std::pin::Pin<Box<[CEntityDescriptor]>> {
        let layout = std::alloc::Layout::array::<CEntityDescriptor>(MAX_SLAB_CAPACITY)
            .unwrap_or_else(|_| {
                std::alloc::handle_alloc_error(std::alloc::Layout::new::<CEntityDescriptor>())
            });
        // SAFETY: `layout` has a non-zero size. All-zero bytes are a valid
        // `CEntityDescriptor` (it is `#[repr(C)]` integers only, and equals
        // `CEntityDescriptor::default()`). The box takes ownership of an
        // allocation made by the global allocator with exactly the layout of
        // `[CEntityDescriptor; MAX_SLAB_CAPACITY]`, which is what it frees with.
        unsafe {
            let ptr = std::alloc::alloc_zeroed(layout) as *mut CEntityDescriptor;
            if ptr.is_null() {
                std::alloc::handle_alloc_error(layout);
            }
            Box::into_pin(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, MAX_SLAB_CAPACITY)))
        }
    }

    pub fn entity_count(&self) -> usize {
        self.records.len()
    }

    pub fn eviction_count(&self) -> u64 {
        self.eviction_count
    }

    pub fn mutation_epoch(&self) -> u64 {
        self.mutation_epoch
    }

    /// Evicts unsubscribed entities in LRU order (`updated_at_ms`) when `estimated_bytes() >
    /// max_bytes`.
    pub fn enforce_byte_budget(&mut self) {
        while self.estimated_bytes() > self.max_bytes {
            let candidate = self
                .records
                .iter()
                .filter(|(k, _)| self.subscribers.get(*k).map_or(true, |s| s.is_empty()))
                .min_by_key(|(_, r)| r.updated_at_ms)
                .map(|(k, _)| k.clone());
            if let Some(key) = candidate {
                self.records.remove(&key);
                self.tombstone_descriptor(&key);
                self.eviction_count += 1;
                self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
            } else {
                break;
            }
        }
    }

    /// Evicts all entities that have zero active UI subscribers (Level 2 Moderate trim).
    pub fn evict_unpinned_entities(&mut self) {
        let unsubscribed: Vec<String> = self
            .records
            .keys()
            .filter(|k| self.subscribers.get(*k).map_or(true, |s| s.is_empty()))
            .cloned()
            .collect();
        for key in unsubscribed {
            self.records.remove(&key);
            self.tombstone_descriptor(&key);
            self.eviction_count += 1;
            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        }
    }

    /// Purges all unsubscribed entities and clears all rollback frames (Level 3 Critical trim).
    pub fn clear_all_unpinned_and_rollback_stack(&mut self) {
        self.rollback_stack.clear();
        self.evict_unpinned_entities();
        self.reinit_slab(self.slab_capacity);
    }

    /// Returns the number of active `EntitySet`s in the arena.
    pub fn set_count(&self) -> usize {
        self.sets.len()
    }

    /// Returns the number of pending optimistic rollback frames in the arena.
    pub fn rollback_stack_len(&self) -> usize {
        self.rollback_stack.len()
    }

    /// Clears all entities, entity sets, set memberships, idempotent delta state,
    /// and optimistic rollback frames (`STATE_SEMANTICS.md` §22 rule 4), and
    /// reinitializes the descriptor slab in place (preserving seqlock `seq`
    /// monotonicity and bumping `slab_generation`). Returns the cleared set IDs.
    pub fn clear_all(&mut self) -> Vec<String> {
        let set_ids: Vec<String> = self.sets.keys().cloned().collect();
        self.records.clear();
        self.sets.clear();
        self.entity_to_sets.clear();
        self.set_name_to_id.clear();
        self.set_id_to_name.clear();
        self.rollback_stack.clear();
        self.applying_optimistic = false;
        self.last_ingested_delta = None;
        self.last_ingested_epoch = 0;
        self.last_ingested_dirty_sets.clear();
        self.last_ingested_op_count = 0;
        self.reinit_slab(DEFAULT_SLAB_CAPACITY);
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        set_ids
    }

    /// Returns `Some((op_count, dirty_set_ids))` when `delta` is the exact same `Arc<StateDelta>`
    /// that was last ingested via [`Self::record_idempotent_delta`] and no entity or set mutation
    /// has occurred in the arena since (`self.mutation_epoch == self.last_ingested_epoch`).
    pub fn can_skip_idempotent_delta(
        &self,
        delta: &std::sync::Arc<proto::StateDelta>,
    ) -> Option<(u32, Vec<String>)> {
        let prev = self.last_ingested_delta.as_ref()?;
        if std::sync::Arc::ptr_eq(prev, delta) && self.last_ingested_epoch == self.mutation_epoch {
            Some((self.last_ingested_op_count, self.last_ingested_dirty_sets.clone()))
        } else {
            None
        }
    }

    pub fn record_idempotent_delta(
        &mut self,
        delta: &std::sync::Arc<proto::StateDelta>,
        op_count: u32,
        dirty_sets: &[String],
    ) {
        self.last_ingested_delta = Some(std::sync::Arc::clone(delta));
        self.last_ingested_epoch = self.mutation_epoch;
        self.last_ingested_dirty_sets.clear();
        self.last_ingested_dirty_sets.extend_from_slice(dirty_sets);
        self.last_ingested_op_count = op_count;
    }

    /// Computes a 64-bit FNV-1a fingerprint over an `EntitySet`'s membership order and each member
    /// entity's current `version` (plus `0` for missing members), so template archetype cache
    /// entries that depend on an external `EntitySet` only hit when both the set and its members
    /// are unchanged.
    pub fn set_fingerprint(&self, set_id: &str) -> u64 {
        let Some(set) = self.sets.get(set_id) else {
            return 0;
        };
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |val: u64| {
            h ^= val;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(set.version);
        mix(set.item_ids.len() as u64);
        for id in &set.item_ids {
            mix(fnv1a_hash_64(id));
            let rec_ver = self.records.get(id).map_or(0, |r| r.version);
            mix(rec_ver);
        }
        h
    }

    /// Registers a callback invoked whenever an Aether UI action or optimistic mutation
    /// produces a binary StateDelta targeting entities or entity sets.
    pub fn set_host_delta_callback(&mut self, cb: HostEntityDeltaCallback) {
        self.host_delta_callback = Some(cb);
    }

    /// Registers a callback invoked whenever an optimistic mutation frame is committed or rolled
    /// back.
    pub fn set_host_finalize_callback(&mut self, cb: HostEntityFinalizeCallback) {
        self.host_finalize_callback = Some(cb);
    }

    /// Reinitializes the slab buffer in-place with a custom clamped capacity and re-indexes
    /// records. Keeps `self.descriptors.as_ptr()` permanently pinned so host DirectByteBuffer /
    /// C pointers never dangle.
    ///
    /// Both phases go through [`Self::store_descriptor`]. The clear is a
    /// per-slot seqlock transaction rather than a bulk `fill` for two reasons:
    /// a host reading a slot while the region is being wiped must see an odd
    /// `seq` and retry instead of reading a half-cleared struct, and a `fill`
    /// would reset every `seq` to zero, which would let a reader that sampled
    /// a counter before the reinit re-read the same value afterwards and
    /// conclude nothing had changed.
    ///
    /// `capacity` is a floor: if more than half of it would be occupied by
    /// the resident records, the slab is sized up (doubling, up to
    /// `MAX_SLAB_CAPACITY`) so that it starts below the compaction threshold.
    /// Records that still do not fit get no descriptor (see
    /// [`Self::update_descriptor_meta`]); no descriptor is ever shared.
    ///
    /// Every call bumps [`Self::get_slab_generation`]: descriptors move, and
    /// the host-visible buffer length may change.
    pub fn reinit_slab(&mut self, capacity: usize) {
        let mut clamped = capacity.clamp(MIN_SLAB_CAPACITY, MAX_SLAB_CAPACITY);
        while self.records.len() > clamped / 2 && clamped < MAX_SLAB_CAPACITY {
            clamped = (clamped * 2).min(MAX_SLAB_CAPACITY);
        }
        self.rebuild_slab(clamped);
    }

    /// Clears `0..capacity` and re-places a descriptor for every record.
    /// Shared by [`Self::reinit_slab`] and automatic compaction / growth.
    ///
    /// Keys that had a descriptor are placed before keys that did not, so
    /// that when records outnumber the slab (only possible at
    /// `MAX_SLAB_CAPACITY`), a rebuild never takes a descriptor away from a
    /// key a host could already see.
    pub(crate) fn rebuild_slab(&mut self, capacity: usize) {
        // Snapshot first: `store_descriptor` needs `&mut self`, which cannot
        // coexist with an iteration borrow of `self.records`.
        let mut pending: Vec<(bool, String, CEntityDescriptor)> = self
            .records
            .iter()
            .map(|(key, record)| {
                (
                    !self.key_to_descriptor_idx.contains_key(key),
                    key.clone(),
                    CEntityDescriptor {
                        key_hash: fnv1a_hash_64(key),
                        version: record.version as u32,
                        flags: 0,
                        field_count: record.field_count() as u32,
                        seq: 0, // Ignored by `store_descriptor`.
                        updated_at_ms: record.updated_at_ms,
                    },
                )
            })
            .collect();
        if pending.len() > capacity {
            pending.sort_by_key(|(undescribed, _, _)| *undescribed);
        }

        self.slab_generation = self.slab_generation.wrapping_add(1);
        self.slab_capacity = capacity;
        for slot in 0..self.slab_capacity {
            self.store_descriptor(slot, CEntityDescriptor::default());
        }
        self.key_to_descriptor_idx.clear();
        self.slab_live = 0;
        self.slab_tombstones = 0;

        for (_, key, desc) in pending {
            // Resolved inside the loop so each probe sees the slots already
            // claimed by earlier iterations.
            match self.probe_for_insert(desc.key_hash) {
                Some(slot) => {
                    self.store_descriptor(slot, desc);
                    self.key_to_descriptor_idx.insert(key, slot);
                    self.slab_live += 1;
                }
                None => {
                    self.descriptor_overflow_count += 1;
                }
            }
        }
    }

    // =========================================================================
    // Entity Accessors
    // =========================================================================

    #[inline]
    pub fn format_key(entity_type: &str, id: &str) -> String {
        let mut key = String::with_capacity(entity_type.len() + 1 + id.len());
        key.push_str(entity_type);
        key.push(':');
        key.push_str(id);
        key
    }

    /// The canonical `type:id` record key an entity op addresses, built from
    /// its explicit `entity_type` and bare `entity_id` (STATE_SEMANTICS §4).
    /// There is no inference: an op without a type, or whose type or id is
    /// empty or contains ':', is an error.
    pub fn op_entity_key(
        op: &::layout_rust_proto::StatePatchOperationView<'_>,
    ) -> Result<String, String> {
        let entity_type = op.entity_type().to_str().unwrap_or_default();
        let id = op.entity_id().to_str().unwrap_or_default();
        Self::typed_key(entity_type, id)
    }

    /// Returns `(entity_type, id, canonical_key)` in a single pass so callers
    /// do not validate and format `type:id` twice per operation.
    #[inline]
    pub fn op_entity_key_parts<'a>(
        op: &::layout_rust_proto::StatePatchOperationView<'a>,
    ) -> Result<(&'a str, &'a str, String), String> {
        let entity_type = op.entity_type().to_str().unwrap_or_default();
        let id = op.entity_id().to_str().unwrap_or_default();
        let key = Self::typed_key(entity_type, id)?;
        Ok((entity_type, id, key))
    }

    /// [`Self::format_key`] after checking that both parts are non-empty and
    /// free of ':', the rule every entity op and patch follows.
    pub fn typed_key(entity_type: &str, id: &str) -> Result<String, String> {
        if entity_type.is_empty() {
            return Err(format!("entity op for id '{id}' has no entity_type"));
        }
        if entity_type.contains(':') {
            return Err(format!("entity_type '{entity_type}' contains ':'"));
        }
        if id.is_empty() {
            return Err(format!("entity op of type '{entity_type}' has no entity_id"));
        }
        if id.contains(':') {
            return Err(format!(
                "entity_id '{id}' contains ':'; send the bare id with entity_type set"
            ));
        }
        Ok(Self::format_key(entity_type, id))
    }

    /// The `(type, id)` parts of a record key. A key with no ':' is one of the
    /// arena's scope records (`state`, `session`, `storage`), not an entity:
    /// its type is the key itself and its id is empty. No entity type is ever
    /// inferred.
    pub(crate) fn split_record_key(key: &str) -> (&str, &str) {
        key.split_once(':').unwrap_or((key, ""))
    }

    #[inline]
    pub fn has_entity(&self, key: &str) -> bool {
        self.records.contains_key(key)
    }

    pub fn get_entity(&self, key: &str) -> Option<&EntityRecord> {
        self.records.get(key)
    }

    pub fn get_entity_proto(&self, key: &str) -> Option<&[u8]> {
        self.records.get(key).map(|r| r.proto_bytes.as_slice())
    }

    /// Stores `proto_bytes` as `key`'s message. A wire-backed record stays
    /// backed by the same message type and reads its fields from the new
    /// bytes.
    pub fn set_entity_proto(&mut self, key: &str, proto_bytes: Vec<u8>) -> EntityRecord {
        let (entity_type, id) = Self::split_record_key(key);
        let record = self
            .records
            .entry(key.to_string())
            .or_insert_with(|| EntityRecord::new(entity_type.to_string(), id.to_string()));
        if record.is_wire_backed() {
            let proto_type = std::mem::take(&mut record.proto_type);
            record.set_wire(proto_bytes, &proto_type);
        } else {
            record.proto_bytes = proto_bytes;
        }
        record.version += 1;
        let result = record.clone();
        self.update_descriptor(key, &result);
        result
    }

    /// Writes a server message for `key` (an entity op's `entity_proto` with a
    /// registered `schema`), making the record wire-backed. REPLACE (`merge ==
    /// false`) replaces the record's message; ADD merges `bytes` into it
    /// (protobuf merge: concatenation) when it already holds the same type.
    ///
    /// The message is the record's server state, so the `fields` overlay stops
    /// shadowing it: a replace drops the whole overlay (and any lazy property
    /// view), a merge drops the overlay fields the merged bytes carry. With a
    /// pending optimistic edit of `key`, overlay fields the edit changed keep
    /// their optimistic value, and the message is written into every rollback
    /// snapshot of the record too, so a rollback restores the current server
    /// state (as [`Self::rebase_server_fields`] does for property writes).
    pub fn apply_entity_wire(
        &mut self,
        key: &str,
        schema: &crate::proto_schema::MessageSchema,
        bytes: &[u8],
        merge: bool,
    ) {
        let (entity_type, id) = Self::split_record_key(key);
        // Scanning the tags validates the framing, so malformed bytes never
        // replace a readable message.
        let present = match crate::proto_wire::present_field_names(schema, bytes) {
            Ok(names) => names,
            Err(e) => {
                aether_warn!("[EntityArena] Rejected malformed entity_proto for '{}': {}", key, e);
                return;
            }
        };
        let incoming_fields: Option<std::collections::HashSet<String>> =
            merge.then(|| present.into_iter().collect());
        let pending = !self.applying_optimistic && self.rollback_stack.has_entity(key);
        let full_name = schema.full_name.as_str();
        let merged = |rec: &EntityRecord| -> Vec<u8> {
            if merge && rec.proto_type == full_name {
                [rec.proto_bytes.as_slice(), bytes].concat()
            } else {
                bytes.to_vec()
            }
        };
        // Overlay fields an optimistic edit changed: they differ from the
        // oldest snapshot of the record, which predates every pending edit.
        let edited: std::collections::HashSet<String> = if pending {
            let frame_ids = self.rollback_stack.frame_ids_with_entity(key);
            let base = frame_ids
                .first()
                .and_then(|oldest| self.rollback_stack.entity_snapshot_mut(oldest, key))
                .and_then(|snapshot| snapshot.clone());
            match self.records.get(key) {
                Some(live) => live
                    .fields
                    .keys()
                    .filter(|f| match &base {
                        Some(b) => live.field_value(f) != b.field_value(f),
                        None => true,
                    })
                    .cloned()
                    .collect(),
                None => Default::default(),
            }
        } else {
            Default::default()
        };
        let shadowed = |field: &str| match &incoming_fields {
            None => true,
            Some(names) => {
                names.contains(field)
                    || schema.field_by_name(field).is_some_and(|f| names.contains(&f.name))
            }
        };

        let record = self
            .records
            .entry(key.to_string())
            .or_insert_with(|| EntityRecord::new(entity_type.to_string(), id.to_string()));
        record.materialize_lazy_in_place();
        let new_bytes = merged(record);
        record.fields.retain(|f, _| edited.contains(f) || !shadowed(f));
        record.typed_fields.retain(|f, _| edited.contains(f) || !shadowed(f));
        record.set_wire(new_bytes, full_name);
        record.version += 1;
        let result = record.clone();
        self.update_descriptor(key, &result);
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);

        if pending {
            let frame_ids = self.rollback_stack.frame_ids_with_entity(key);
            let oldest = frame_ids.first().cloned();
            for frame_id in &frame_ids {
                let Some(snapshot) = self.rollback_stack.entity_snapshot_mut(frame_id, key) else {
                    continue;
                };
                if snapshot.is_none() {
                    if Some(frame_id) != oldest.as_ref() {
                        continue;
                    }
                    // The record did not exist before the pending edit created
                    // it; it does on the server now, so a rollback restores that.
                    *snapshot = Some(EntityRecord::new(entity_type.to_string(), id.to_string()));
                }
                let Some(snap) = snapshot.as_mut() else { continue };
                snap.materialize_lazy_in_place();
                let snap_bytes = merged(snap);
                snap.fields.retain(|f, _| !shadowed(f));
                snap.typed_fields.retain(|f, _| !shadowed(f));
                snap.set_wire(snap_bytes, full_name);
            }
        }
    }

    pub fn get_entity_field(&self, key: &str, field: &str) -> Option<String> {
        self.records.get(key).and_then(|r| {
            r.fields.get(field).cloned().or_else(|| match &r.lazy_props {
                Some(lazy) => lazy.get_field_str(field),
                None => r.wire_field(field).map(|v| v.to_state_string()),
            })
        })
    }

    pub fn set_entity(
        &mut self,
        entity_type: &str,
        id: &str,
        fields: HashMap<String, String>,
    ) -> EntityRecord {
        let key = Self::format_key(entity_type, id);
        let record = self
            .records
            .entry(key.clone())
            .or_insert_with(|| EntityRecord::new(entity_type.to_string(), id.to_string()));
        record.materialize_lazy_in_place();

        for (k, v) in fields {
            record.typed_fields.remove(&k);
            record.fields.insert(k, v);
        }
        record.version += 1;
        let result = record.clone();
        self.update_descriptor(&key, &result);
        result
    }

    /// [`Self::set_entity`] for typed values: each field keeps its typed value
    /// (read back by [`EntityRecord::field_value`]) next to its string form.
    ///
    /// This is how server data reaches a record (resource rows, entity ops in a
    /// `StateDelta`), so it is rebased under any pending optimistic edit of the
    /// record first ([`Self::rebase_server_fields`]).
    pub fn set_entity_typed(
        &mut self,
        entity_type: &str,
        id: &str,
        fields: HashMap<String, crate::ast_evaluator::EvaluatedValue>,
    ) -> EntityRecord {
        let key = Self::format_key(entity_type, id);
        let fields = self.rebase_server_fields(&key, entity_type, id, fields);
        let record = self
            .records
            .entry(key.clone())
            .or_insert_with(|| EntityRecord::new(entity_type.to_string(), id.to_string()));
        for (k, v) in fields {
            record.fields.insert(k.clone(), v.to_state_string());
            record.typed_fields.insert(k, v);
        }
        record.version += 1;
        let result = record.clone();
        self.update_descriptor(&key, &result);
        result
    }

    /// Rebases a server write of `fields` to `key` under the record's pending
    /// optimistic edits (frames on the rollback stack that captured `key`),
    /// and returns the fields to write to the live record.
    ///
    /// A field a pending edit changed -- it differs from the oldest frame's
    /// snapshot, which is the record before every pending edit -- keeps its
    /// optimistic value; the server value goes into that snapshot instead, so
    /// a rollback restores the server's current value rather than a stale one.
    /// Every other field is the server's: it is written live and into every
    /// frame's snapshot. With no pending edit, `fields` is returned as is.
    pub(crate) fn rebase_server_fields(
        &mut self,
        key: &str,
        entity_type: &str,
        id: &str,
        fields: HashMap<String, crate::ast_evaluator::EvaluatedValue>,
    ) -> HashMap<String, crate::ast_evaluator::EvaluatedValue> {
        if self.applying_optimistic || !self.rollback_stack.has_entity(key) {
            return fields;
        }
        let frame_ids = self.rollback_stack.frame_ids_with_entity(key);
        let Some(oldest) = frame_ids.first().cloned() else {
            return fields;
        };
        let base = self.rollback_stack.entity_snapshot_mut(&oldest, key).and_then(|p| p.clone());
        let live = self.records.get(key);
        let edited = |field: &str| match (&base, live) {
            (None, Some(rec)) => rec.field_value(field).is_some(),
            (Some(b), Some(rec)) => rec.field_value(field) != b.field_value(field),
            (_, None) => false,
        };
        let (pending, server): (HashMap<_, _>, HashMap<_, _>) =
            fields.into_iter().partition(|(f, _)| edited(f));

        let write = |rec: &mut EntityRecord, f: &str, v: &crate::ast_evaluator::EvaluatedValue| {
            rec.materialize_lazy_in_place();
            rec.fields.insert(f.to_string(), v.to_state_string());
            rec.typed_fields.insert(f.to_string(), v.clone());
        };
        for frame_id in &frame_ids {
            let is_oldest = *frame_id == oldest;
            let Some(snapshot) = self.rollback_stack.entity_snapshot_mut(frame_id, key) else {
                continue;
            };
            if snapshot.is_none() {
                if !is_oldest {
                    continue;
                }
                // The record did not exist before the pending edit created it;
                // it does on the server now, so a rollback restores that.
                *snapshot = Some(EntityRecord::new(entity_type.to_string(), id.to_string()));
            }
            let Some(rec) = snapshot.as_mut() else { continue };
            for (f, v) in &server {
                write(rec, f, v);
            }
            if is_oldest {
                for (f, v) in &pending {
                    write(rec, f, v);
                }
            }
        }
        server
    }

    /// Applies a partial merge (`fields` additions/updates and `remove_fields` removals) to
    /// `(entity_type, id)`. Returns `true` if the entity was created or any field value changed,
    /// or `false` if the entity already existed and all target fields already held identical values
    /// (leaving `version` and `mutation_epoch` untouched).
    pub fn merge_entity_patch(
        &mut self,
        entity_type: &str,
        id: &str,
        fields: HashMap<String, crate::ast_evaluator::EvaluatedValue>,
        remove_fields: &[String],
    ) -> bool {
        let key = Self::format_key(entity_type, id);
        if let Some(record) = self.records.get_mut(&key) {
            let any_field_changed =
                fields.iter().any(|(k, v)| record.field_value(k).as_ref() != Some(v));
            let any_removed = remove_fields.iter().any(|rf| record.field_value(rf).is_some());
            if !any_field_changed && !any_removed {
                return false;
            }
            if !remove_fields.is_empty() && record.lazy_props.is_some() {
                record.materialize_lazy_in_place();
            }
            for rf in remove_fields {
                record.remove_field(rf);
            }
            for (k, v) in fields {
                record.fields.insert(k.clone(), v.to_state_string());
                record.typed_fields.insert(k, v);
            }
            record.version += 1;
            let (version, field_count, updated_at_ms) =
                (record.version as u32, record.field_count() as u32, record.updated_at_ms);
            self.update_descriptor_meta(&key, version, field_count, updated_at_ms);
            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
            true
        } else {
            let mut record = EntityRecord::new(entity_type.to_string(), id.to_string());
            for (k, v) in fields {
                record.fields.insert(k.clone(), v.to_state_string());
                record.typed_fields.insert(k, v);
            }
            let (version, field_count, updated_at_ms) =
                (record.version as u32, record.field_count() as u32, record.updated_at_ms);
            self.records.insert(key.clone(), record);
            self.update_descriptor_meta(&key, version, field_count, updated_at_ms);
            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
            true
        }
    }

    pub fn set_entity_field(&mut self, key: &str, field: &str, value: &str) {
        let (entity_type, id) = Self::split_record_key(key);

        let (version, field_count, updated_at_ms) = {
            let record = self
                .records
                .entry(key.to_string())
                .or_insert_with(|| EntityRecord::new(entity_type.to_string(), id.to_string()));
            record.materialize_lazy_in_place();
            record.typed_fields.remove(field);
            record.fields.insert(field.to_string(), value.to_string());
            record.version += 1;
            (record.version as u32, record.field_count() as u32, record.updated_at_ms)
        };
        self.update_descriptor_meta(key, version, field_count, updated_at_ms);
    }

    pub fn delete_entity(&mut self, key: &str) -> Option<EntityRecord> {
        let removed = self.records.remove(key);
        self.tombstone_descriptor(key);
        if removed.is_some() {
            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        }
        removed
    }

    /// Marks `key`'s descriptor deleted (a tombstone) and drops it from the
    /// index. Used by deletes and evictions alike: to a host, both mean the
    /// entity is no longer resident.
    ///
    /// The tombstone keeps `key_hash`, so a host that looks the key up sees
    /// it deleted rather than missing, and [`Self::probe_for_insert`] revives
    /// this same slot if the key comes back. Probe chains run through
    /// tombstones, so marking (rather than emptying) the slot keeps every
    /// other key reachable.
    pub(crate) fn tombstone_descriptor(&mut self, key: &str) {
        // Resolve the slot the way it was assigned, not by recomputing
        // `hash % capacity`.
        //
        // Descriptors are placed by open addressing with linear probing, so an
        // entity whose home slot was taken lives at some later slot and
        // `key_to_descriptor_idx` is the record of where. This used to index
        // the slab at `hash % slab_capacity` directly, which is only correct
        // when the home slot was free. On a collision it did two wrong things
        // at once: it set the deleted flag on whichever unrelated entity owned
        // the home slot, and it left the descriptor for the entity actually
        // being deleted untouched and live. Both are visible to Java and Swift
        // through the shared descriptor buffer, so the observable result was a
        // live entity reported deleted and a deleted entity reported live.
        //
        // The index is authoritative (every live descriptor has an entry), so
        // a key with no entry has no live descriptor and there is nothing to
        // do: probing for it could only find another key that happens to share
        // its 64-bit hash. The `key_hash` check guards the entry itself.
        let Some(slot) = self.key_to_descriptor_idx.remove(key) else {
            return;
        };
        let hash = fnv1a_hash_64(key);
        if slot < self.slab_capacity
            && self.descriptors[slot].key_hash == hash
            && self.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED == 0
        {
            // Read-modify-write under the seqlock: the writer is exclusive
            // (callers hold the arena `RwLock` for writing), so reading the
            // current payload here cannot race another writer.
            let mut desc = self.descriptors[slot];
            desc.flags |= DESCRIPTOR_FLAG_DELETED;
            self.store_descriptor(slot, desc);
            self.slab_live -= 1;
            self.slab_tombstones += 1;
        }
    }

    // =========================================================================
    // EntitySet Collection Engine
    // =========================================================================

    pub fn get_set(&self, set_id: &str) -> Option<&EntitySetRecord> {
        self.sets.get(set_id)
    }

    pub fn get_set_items(&self, set_id: &str) -> Vec<String> {
        self.sets.get(set_id).map(|s| s.item_ids.clone()).unwrap_or_default()
    }

    /// Interns `set_id` to a compact [`SetId`] in $O(1)$.
    #[inline]
    pub fn intern_set_id(&mut self, set_id: &str) -> SetId {
        if let Some(&id) = self.set_name_to_id.get(set_id) {
            return id;
        }
        let id = SetId(self.set_id_to_name.len() as u32);
        let owned = set_id.to_string();
        self.set_id_to_name.push(owned.clone());
        self.set_name_to_id.insert(owned, id);
        id
    }

    /// Resolves an interned [`SetId`] back to its string name in $O(1)$.
    #[inline]
    pub fn set_name(&self, id: SetId) -> Option<&str> {
        self.set_id_to_name.get(id.0 as usize).map(String::as_str)
    }

    /// Returns the inline [`SmallSetIds`] of all `EntitySet`s containing `entity_key`
    /// without cloning `String`s or allocating a temporary `HashSet`.
    #[inline]
    pub fn sets_containing_ids(&self, entity_key: &str) -> Option<&SmallSetIds> {
        self.entity_to_sets.get(entity_key)
    }

    #[inline]
    pub(crate) fn register_set_items_index(&mut self, set_id: &str, item_ids: &[String]) {
        let sid = self.intern_set_id(set_id);
        let extra = item_ids.len().saturating_sub(self.entity_to_sets.len());
        if extra > 0 {
            self.entity_to_sets.reserve(extra);
        }
        for id in item_ids {
            if let Some(sets) = self.entity_to_sets.get_mut(id.as_str()) {
                sets.insert(sid);
            } else {
                self.entity_to_sets.insert(id.clone(), SmallSetIds::One(sid));
            }
        }
    }

    #[inline]
    pub(crate) fn unregister_set_items_index(&mut self, set_id: &str, item_ids: &[String]) {
        let Some(&sid) = self.set_name_to_id.get(set_id) else {
            return;
        };
        for id in item_ids {
            let should_remove = if let Some(sets) = self.entity_to_sets.get_mut(id.as_str()) {
                sets.remove(sid);
                sets.is_empty()
            } else {
                false
            };
            if should_remove {
                self.entity_to_sets.remove(id.as_str());
            }
        }
    }

    /// Appends every `EntitySet` id that lists `entity_key` (a canonical `type:id` record key)
    /// into `out` in $O(1)$ using the inverted index.
    pub fn extend_sets_containing(&self, entity_key: &str, out: &mut HashSet<String>) {
        if let Some(sets) = self.entity_to_sets.get(entity_key) {
            sets.for_each(|sid| {
                if let Some(name) = self.set_name(sid) {
                    if !out.contains(name) {
                        out.insert(name.to_string());
                    }
                }
            });
        }
    }

    /// Ids of every `EntitySet` that lists the entity `entity_key` (a canonical
    /// `type:id` record key), so an entity write can invalidate the repeaters
    /// bound to those sets.
    pub fn sets_containing(&self, entity_key: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(sets) = self.entity_to_sets.get(entity_key) {
            sets.for_each(|sid| {
                if let Some(name) = self.set_name(sid) {
                    out.push(name.to_string());
                }
            });
        }
        out
    }

    pub fn set_set(&mut self, set_id: &str, set: EntitySetRecord) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        if let Some(old) = self.sets.remove(set_id) {
            self.unregister_set_items_index(set_id, &old.item_ids);
        }
        self.register_set_items_index(set_id, &set.item_ids);
        self.sets.insert(set_id.to_string(), set);
    }

    pub fn patch_set_add(&mut self, set_id: &str, item_ids: Vec<String>, prepend: bool) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        self.register_set_items_index(set_id, &item_ids);
        if let Some(set) = self.sets.get_mut(set_id) {
            if prepend {
                let mut new_items = item_ids;
                new_items.extend(set.item_ids.drain(..));
                set.item_ids = new_items;
            } else {
                set.item_ids.extend(item_ids);
            }
            set.version += 1;
        } else {
            let mut set = EntitySetRecord::new(set_id.to_string());
            set.item_ids = item_ids;
            set.version += 1;
            self.sets.insert(set_id.to_string(), set);
        }
    }

    /// Removes every occurrence of `item_ids` from set `set_id`.
    ///
    /// One pass over the set plus work proportional to `item_ids`: a removed
    /// id cannot survive the `retain`, so each one leaves the inverted index
    /// without hashing the (possibly long) remainder of the set.
    pub fn patch_set_remove(&mut self, set_id: &str, item_ids: &[String]) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        if let Some(set) = self.sets.get_mut(set_id) {
            let before = set.item_ids.len();
            if let [target] = item_ids {
                set.item_ids.retain(|id| id != target);
            } else {
                let targets: aether_common::FastHashSet<&str> =
                    item_ids.iter().map(String::as_str).collect();
                set.item_ids.retain(|id| !targets.contains(id.as_str()));
            }
            set.version += 1;
            if set.item_ids.len() != before {
                self.unregister_set_items_index(set_id, item_ids);
            }
        }
    }

    pub fn patch_set_move(&mut self, set_id: &str, item_id: &str, target_id: &str) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        if let Some(set) = self.sets.get_mut(set_id) {
            if let Some(src_idx) = set.item_ids.iter().position(|id| id == item_id) {
                let item = set.item_ids.remove(src_idx);
                if let Some(dst_idx) = set.item_ids.iter().position(|id| id == target_id) {
                    set.item_ids.insert(dst_idx, item);
                } else {
                    set.item_ids.push(item);
                }
                set.version += 1;
            }
        }
    }

    /// Replaces set `set_id`'s members with `item_ids`. Updates the inverted index in place
    /// without allocating intermediate `HashSet`s or `Vec<String>` clones: existing keys that
    /// remain in the set reuse their `entity_to_sets` map entry in place.
    pub fn patch_set_replace(&mut self, set_id: &str, item_ids: Vec<String>) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        let sid = self.intern_set_id(set_id);
        if let Some(old) = self.sets.get(set_id) {
            for id in &old.item_ids {
                if let Some(sets) = self.entity_to_sets.get_mut(id.as_str()) {
                    sets.remove(sid);
                }
            }
        }
        let extra = item_ids.len().saturating_sub(self.entity_to_sets.len());
        if extra > 0 {
            self.entity_to_sets.reserve(extra);
        }
        for id in &item_ids {
            if let Some(sets) = self.entity_to_sets.get_mut(id.as_str()) {
                sets.insert(sid);
            } else {
                self.entity_to_sets.insert(id.clone(), SmallSetIds::One(sid));
            }
        }
        if let Some(old) = self.sets.get(set_id) {
            for id in &old.item_ids {
                if self.entity_to_sets.get(id.as_str()).is_some_and(SmallSetIds::is_empty) {
                    self.entity_to_sets.remove(id.as_str());
                }
            }
        }
        if let Some(set) = self.sets.get_mut(set_id) {
            set.item_ids = item_ids;
            set.version += 1;
        } else {
            let mut set = EntitySetRecord::new(set_id.to_string());
            set.item_ids = item_ids;
            set.version += 1;
            self.sets.insert(set_id.to_string(), set);
        }
    }

    // =========================================================================
    // Inverted Dependency Index & Subscribers
    // =========================================================================

    pub fn subscribe(&mut self, entity_or_set_key: &str, subscriber_id: &str) {
        self.subscribers
            .entry(entity_or_set_key.to_string())
            .or_default()
            .insert(subscriber_id.to_string());
    }

    pub fn unsubscribe(&mut self, entity_or_set_key: &str, subscriber_id: &str) {
        if let Some(subs) = self.subscribers.get_mut(entity_or_set_key) {
            subs.remove(subscriber_id);
            if subs.is_empty() {
                self.subscribers.remove(entity_or_set_key);
            }
        }
    }

    pub fn get_subscribers(&self, entity_or_set_key: &str) -> HashSet<String> {
        self.subscribers.get(entity_or_set_key).cloned().unwrap_or_default()
    }

    // =========================================================================
    // Descriptor Slab Management (DirectByteBuffer / Zero-Copy Memory)
    // =========================================================================
}

// =============================================================================
// Public UniFFI / C-ABI Export Functions
// =============================================================================

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_get_field(key: String, field: String) -> String {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_entity_field(&key, &field).unwrap_or_default()
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_set_field(key: String, field: String, value: String) {
    let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
    arena.set_entity_field(&key, &field, &value);
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_put_proto(key: String, proto_bytes: Vec<u8>) {
    let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
    arena.set_entity_proto(&key, proto_bytes);
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_get_proto(key: String) -> Vec<u8> {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_entity_proto(&key).unwrap_or_default().to_vec()
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_set_get_items(set_id: String) -> Vec<String> {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_set_items(&set_id)
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_apply_state_delta_bytes(bytes: Vec<u8>) -> bool {
    if let Ok(delta) = proto::StateDelta::parse(&bytes) {
        let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
        return arena.apply_state_delta_proto(&delta).is_ok();
    }
    false
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_apply_optimistic_mutation(rollback_id: String, delta_bytes: Vec<u8>) -> bool {
    if let Ok(delta) = proto::StateDelta::parse(&delta_bytes) {
        let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
        return arena.apply_optimistic_mutation(&rollback_id, &delta).is_ok();
    }
    false
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_commit_mutation(rollback_id: String) -> bool {
    let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
    arena.commit_mutation(&rollback_id)
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_rollback_mutation(rollback_id: String) -> bool {
    let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
    arena.rollback_mutation(&rollback_id)
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_arena_descriptor_ptr() -> u64 {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_descriptor_buffer_ptr()
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_arena_descriptor_len() -> u64 {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_descriptor_buffer_len()
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_arena_init(capacity: u32) -> bool {
    let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
    arena.reinit_slab(capacity as usize);
    true
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_arena_capacity() -> u32 {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_slab_capacity() as u32
}

/// The descriptor slab's layout generation ([`EntityArena::get_slab_generation`]).
/// A host re-fetches its buffer view (pointer and length) and any cached slot
/// indices when this changes.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_entity_arena_slab_generation() -> u64 {
    let arena = GLOBAL_ENTITY_ARENA.read().unwrap_or_else(|e| e.into_inner());
    arena.get_slab_generation()
}

/// Zero-copy C-ABI entry point for iOS/Swift host adapters pushing raw Protobuf wire bytes into
/// EntityArena.
#[no_mangle]
pub unsafe extern "C" fn c_entity_arena_put_proto(
    key_ptr: *const u8,
    key_len: usize,
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> u8 {
    if key_ptr.is_null() || key_len == 0 || (bytes_ptr.is_null() && bytes_len > 0) {
        return 0;
    }
    // Entity payloads are host-relayed server data; refuse anything past the
    // policy ceiling before it is copied into the arena.
    if bytes_len > crate::constants::SECURITY_MAX_ENTITY_PAYLOAD_BYTES {
        return 0;
    }
    let key_slice = std::slice::from_raw_parts(key_ptr, key_len);
    if let Ok(key) = std::str::from_utf8(key_slice) {
        let slice =
            if bytes_len == 0 { &[] } else { std::slice::from_raw_parts(bytes_ptr, bytes_len) };
        let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
        arena.set_entity_proto(key, slice.to_vec());
        return 1;
    }
    0
}

/// Zero-copy C-ABI entry point for iOS/Swift host adapters applying a serialized StateDelta
/// protobuf.
#[no_mangle]
pub unsafe extern "C" fn c_entity_arena_apply_delta_proto(bytes_ptr: *const u8, len: usize) -> u8 {
    if bytes_ptr.is_null() || len == 0 || len > crate::constants::SECURITY_MAX_ENTITY_PAYLOAD_BYTES
    {
        return 0;
    }
    let slice = std::slice::from_raw_parts(bytes_ptr, len);
    if aether_apply_state_delta_bytes(slice.to_vec()) {
        1
    } else {
        0
    }
}

#[path = "entity_arena_deltas.rs"]
mod entity_arena_deltas;
#[cfg(test)]
#[path = "entity_arena_tests.rs"]
mod entity_arena_tests;
#[path = "entity_wire_codec.rs"]
mod entity_wire_codec;

pub use entity_wire_codec::*;
