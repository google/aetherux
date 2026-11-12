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

//! Open-addressed descriptor slab probing, RFC 6902 `StateDelta` application, and optimistic
//! mutations.

use super::*;

impl EntityArena {
    /// Picks the slot a key that is *not* in `key_to_descriptor_idx` should be
    /// written to, using open-addressed linear probing from `hash % capacity`.
    ///
    /// The probe walks past live slots and tombstones and stops at the first
    /// empty slot (`key_hash == 0`), which ends every chain. It returns, in
    /// order of preference:
    ///
    /// 1. A tombstone carrying this same `hash` (the key's own former slot, deleted earlier).
    ///    Reusing it keeps the invariant that at most one slot carries a given `key_hash`, so a
    ///    host scanning for the key can never find a stale tombstone ahead of the live slot.
    /// 2. The first tombstone seen on the probe path.
    /// 3. The empty slot that ended the probe.
    ///
    /// A *live* slot with this hash is never returned: the index covers every
    /// live descriptor, so such a slot belongs to a different key that shares
    /// the 64-bit hash, and overwriting it would corrupt that key's
    /// descriptor. `None` means there is no free or tombstoned slot at all;
    /// the caller must then skip the descriptor rather than clobber one.
    pub(crate) fn probe_for_insert(&mut self, hash: u64) -> Option<usize> {
        let cap = self.slab_capacity;
        let start = (hash as usize) % cap;
        let mut first_tombstone = None;
        let mut result = None;
        let mut probes = cap;
        for offset in 0..cap {
            let slot = (start + offset) % cap;
            let existing = &self.descriptors[slot];
            if existing.key_hash == 0 {
                result = Some(first_tombstone.unwrap_or(slot));
                probes = offset + 1;
                break;
            }
            if existing.flags & DESCRIPTOR_FLAG_DELETED != 0 {
                if existing.key_hash == hash {
                    result = Some(slot);
                    probes = offset + 1;
                    break;
                }
                if first_tombstone.is_none() {
                    first_tombstone = Some(slot);
                }
            }
        }
        #[cfg(test)]
        {
            self.max_probe_len = self.max_probe_len.max(probes);
        }
        let _ = probes;
        result.or(first_tombstone)
    }

    /// Looks up the live descriptor slot carrying `hash` by replaying the
    /// probe: past live slots and tombstones, stopping at an empty slot. Only
    /// tests need this; the arena itself resolves keys through the index.
    #[cfg(test)]
    pub(crate) fn probe_live_slot(&self, hash: u64) -> Option<usize> {
        let cap = self.slab_capacity;
        let start = (hash as usize) % cap;
        for offset in 0..cap {
            let slot = (start + offset) % cap;
            let existing = &self.descriptors[slot];
            if existing.key_hash == 0 {
                return None;
            }
            if existing.key_hash == hash && existing.flags & DESCRIPTOR_FLAG_DELETED == 0 {
                return Some(slot);
            }
        }
        None
    }

    /// Makes room for one more descriptor before a new key is placed, so that
    /// probe chains stay short and (below `MAX_SLAB_CAPACITY`) an empty slot
    /// is always left to end them.
    ///
    /// Nothing happens while live + tombstoned slots stay within a 0.75 load
    /// factor. Past it:
    ///
    /// * If live entries alone would fill at most half the slab, the excess is tombstones: compact
    ///   (rebuild in place). Tombstones are then at least a quarter of the slab, so compaction
    ///   costs amortized O(1) per insert.
    /// * Otherwise, below `MAX_SLAB_CAPACITY`, grow to double the capacity.
    /// * At `MAX_SLAB_CAPACITY`, the slab is allowed to fill past 0.75, up to every slot. It is
    ///   compacted once tombstones reach 1/16 of it. (A full slab only lengthens the probe of a new
    ///   key; known keys never probe.)
    ///
    /// Compaction and growth are both [`Self::rebuild_slab`], which bumps the
    /// slab generation hosts poll to re-fetch the buffer.
    pub(crate) fn ensure_slab_room(&mut self) {
        let cap = self.slab_capacity;
        let used = self.slab_live + self.slab_tombstones + 1;
        if used <= cap * 3 / 4 {
            return;
        }
        if self.slab_live < cap / 2 {
            self.rebuild_slab(cap);
        } else if cap < MAX_SLAB_CAPACITY {
            self.rebuild_slab((cap * 2).min(MAX_SLAB_CAPACITY));
        } else if self.slab_tombstones >= cap / 16 {
            self.rebuild_slab(cap);
        }
    }

    /// The **only** sanctioned way to mutate a descriptor slot.
    ///
    /// Publishes `payload` into `slot` using the seqlock write protocol
    /// documented on [`CEntityDescriptor`], so that a host reading the same
    /// bytes through a `DirectByteBuffer` (Java) or a raw pointer (Swift) can
    /// detect that it read a struct mid-update:
    ///
    /// 1. Load the slot's current `seq` and force it odd (`seq | 1`). Store that with `Release`.
    ///    Readers now see "write in progress".
    /// 2. Write the payload fields.
    /// 3. Store `odd + 1` (even again, and strictly greater than the value any reader could have
    ///    sampled before step 1) with `Release`.
    ///
    /// The `compiler_fence`s keep the payload stores pinned between the two
    /// sequence stores; the `Release` orderings keep the hardware from making
    /// the payload visible after the closing counter bump.
    ///
    /// One window this does *not* close: a release store is a one-way barrier,
    /// so on a weakly ordered target a payload store may in principle become
    /// visible before the opening odd store does, and a reader that samples the
    /// counter in between would accept a torn payload. Closing it needs a full
    /// barrier after step 1 rather than a compiler fence. It is left open
    /// deliberately -- the two counter stores are to the same address and so
    /// can never be reordered with each other, which bounds the exposure to a
    /// single reader sample landing inside a handful of instructions, and a
    /// full barrier on every descriptor write would be paid by the 65,536-slot
    /// clear in `reinit_slab`. Revisit if descriptors ever carry data where a
    /// torn read is worse than a stale one.
    ///
    /// `payload.seq` is ignored: the counter belongs to the slot, not to the
    /// caller, and is never reset. It is bumped by exactly two per call when
    /// the slot was at rest, so it stays monotonically non-decreasing for the
    /// life of the process (modulo `u32` wraparound, which is harmless -- a
    /// reader only compares two samples for equality).
    ///
    /// Out-of-range `slot` values are ignored rather than panicking: this is
    /// reachable from JNI and the C ABI, where a panic would unwind into
    /// foreign frames.
    pub(crate) fn store_descriptor(&mut self, slot: usize, payload: CEntityDescriptor) {
        self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
        if slot >= self.descriptors.len() {
            return;
        }
        // SAFETY:
        // * `slot` is bounds-checked immediately above, so `base` points at a live, properly
        //   aligned `CEntityDescriptor` owned by `self` and pinned for the life of the arena.
        // * `&mut self` (plus the `RwLock` around `GLOBAL_ENTITY_ARENA`) makes this the only
        //   writer, so the read-modify-write of `seq` needs no compare-exchange.
        // * `AtomicU32` is guaranteed to have the same size, alignment, and bit representation as
        //   `u32`, so reinterpreting the `seq` field as one is sound. (`AtomicU32::from_ptr` would
        //   say this more directly but is newer than the toolchain this crate is built with.)
        // * Hosts read this memory without synchronization. That is the whole reason for the
        //   sequence counter; it cannot be expressed as a data-race-free Rust program.
        unsafe {
            let base: *mut CEntityDescriptor = self.descriptors.as_mut_ptr().add(slot);
            let seq_atomic: &AtomicU32 = &*(std::ptr::addr_of!((*base).seq) as *const AtomicU32);

            // Phase 1: announce "write in progress" with an odd counter.
            let odd = seq_atomic.load(Ordering::Relaxed) | 1;
            seq_atomic.store(odd, Ordering::Release);
            compiler_fence(Ordering::Release);

            // Phase 2: payload. Plain stores are fine; the fences on either
            // side are what stop the compiler from hoisting or sinking them
            // out of the critical section.
            (*base).key_hash = payload.key_hash;
            (*base).version = payload.version;
            (*base).flags = payload.flags;
            (*base).field_count = payload.field_count;
            (*base).updated_at_ms = payload.updated_at_ms;

            // Phase 3: publish. `wrapping_add` because overflow here is
            // benign and a panic on the JNI path is not.
            compiler_fence(Ordering::Release);
            seq_atomic.store(odd.wrapping_add(1), Ordering::Release);
        }
    }

    /// Publishes `key`'s metadata to its descriptor slot.
    ///
    /// Known keys are updated in place through the index, with no probe and
    /// no allocation. A new key may first trigger compaction or growth
    /// ([`Self::ensure_slab_room`]), then takes a slot from
    /// [`Self::probe_for_insert`]; only then is the key string copied into the
    /// index.
    ///
    /// A live descriptor is never overwritten to make room. If the slab is
    /// full at `MAX_SLAB_CAPACITY` (65,536 live descriptors), the key gets no
    /// descriptor: its record still lives in `records` and every Rust-side
    /// read works, but hosts scanning the slab report it as not resident.
    /// [`Self::descriptor_overflow_count`] counts these, and the next write to
    /// the key retries once room frees up.
    pub(crate) fn update_descriptor_meta(
        &mut self,
        key: &str,
        version: u32,
        field_count: u32,
        updated_at_ms: u64,
    ) {
        let hash = fnv1a_hash_64(key);
        let desc = CEntityDescriptor {
            key_hash: hash,
            version,
            flags: 0,
            field_count,
            seq: 0, // Ignored by `store_descriptor`; the slot owns its counter.
            updated_at_ms,
        };

        if self.store_indexed_descriptor(key, desc) {
            return;
        }
        if self.slab_live >= self.slab_capacity && self.slab_capacity >= MAX_SLAB_CAPACITY {
            // Every slot is live: nothing to probe for.
            self.descriptor_overflow_count += 1;
            return;
        }
        self.ensure_slab_room();
        // A rebuild re-places every record, which already includes this one
        // when the caller stored the record before publishing its descriptor.
        if self.store_indexed_descriptor(key, desc) {
            return;
        }
        match self.probe_for_insert(hash) {
            Some(slot) => {
                if self.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED != 0 {
                    self.slab_tombstones -= 1;
                }
                self.store_descriptor(slot, desc);
                self.slab_live += 1;
                self.key_to_descriptor_idx.insert(key.to_string(), slot);
            }
            None => {
                self.descriptor_overflow_count += 1;
            }
        }
    }

    /// Writes `desc` in place if `key` is indexed and its slot still carries
    /// the key's hash. Returns whether it did.
    #[inline]
    pub(crate) fn store_indexed_descriptor(&mut self, key: &str, desc: CEntityDescriptor) -> bool {
        let Some(&slot) = self.key_to_descriptor_idx.get(key) else {
            return false;
        };
        if slot < self.slab_capacity
            && self.descriptors[slot].key_hash == desc.key_hash
            && self.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED == 0
        {
            self.store_descriptor(slot, desc);
            return true;
        }
        // Unreachable while the index invariant holds. Drop the bad entry
        // rather than write through it into a slot owned by another key.
        self.key_to_descriptor_idx.remove(key);
        false
    }

    pub(crate) fn update_descriptor(&mut self, key: &str, record: &EntityRecord) {
        self.update_descriptor_meta(
            key,
            record.version as u32,
            record.field_count() as u32,
            record.updated_at_ms,
        );
    }

    pub fn get_descriptor_buffer_ptr(&self) -> u64 {
        self.descriptors.as_ptr() as u64
    }

    pub fn get_descriptor_buffer_len(&self) -> u64 {
        (self.slab_capacity * std::mem::size_of::<CEntityDescriptor>()) as u64
    }

    pub fn get_slab_capacity(&self) -> usize {
        self.slab_capacity
    }

    /// The descriptor slab's layout generation.
    ///
    /// Changes whenever the slab is rebuilt: an explicit [`Self::reinit_slab`]
    /// or an automatic tombstone compaction or growth. A rebuild may move any
    /// descriptor to another slot and may change [`Self::get_slab_capacity`]
    /// (and so [`Self::get_descriptor_buffer_len`]); the buffer address never
    /// changes. Hosts that cache a buffer view or slot indices re-fetch them
    /// when this differs from the value they cached.
    pub fn get_slab_generation(&self) -> u64 {
        self.slab_generation
    }

    /// Descriptor placements skipped, per attempt, because the slab was full
    /// at `MAX_SLAB_CAPACITY` (see [`Self::update_descriptor_meta`]).
    pub fn descriptor_overflow_count(&self) -> u64 {
        self.descriptor_overflow_count
    }

    // =========================================================================
    // RFC 6902 StateDelta 5-Target Scope Router
    // =========================================================================

    pub fn apply_state_delta_proto(&mut self, delta: &proto::StateDelta) -> Result<(), String> {
        for op in delta.operations() {
            self.apply_patch_op(op)?;
        }
        Ok(())
    }

    pub fn apply_state_delta_arc(
        &mut self,
        delta: &std::sync::Arc<proto::StateDelta>,
    ) -> Result<(), String> {
        for (idx, op) in delta.operations().iter().enumerate() {
            self.apply_patch_op_from_arc(delta, idx, op)?;
        }
        Ok(())
    }

    /// Zero-copy fast path for [`Self::apply_patch_op`] when the caller holds an
    /// `Arc<proto::StateDelta>`: entity property maps are retained as a [`LazyEntityProps`]
    /// view into the UPB arena instead of eagerly cloning every key and value into two `HashMap`s.
    pub fn apply_patch_op_from_arc(
        &mut self,
        delta: &std::sync::Arc<proto::StateDelta>,
        op_index: usize,
        op: ::layout_rust_proto::StatePatchOperationView<'_>,
    ) -> Result<(), String> {
        self.apply_patch_op_from_arc_with_key(delta, op_index, op, None)
    }

    /// [`Self::apply_patch_op_from_arc`] with an optional pre-validated
    /// `(entity_type, id, canonical_key)` tuple so callers do not format `type:id` twice.
    pub fn apply_patch_op_from_arc_with_key(
        &mut self,
        delta: &std::sync::Arc<proto::StateDelta>,
        op_index: usize,
        op: ::layout_rust_proto::StatePatchOperationView<'_>,
        preparsed_key: Option<(&str, &str, &str)>,
    ) -> Result<(), String> {
        let verb = op.op();
        if Self::is_entity_op(&op)
            && matches!(verb, proto::PatchOpType::PatchOpReplace | proto::PatchOpType::PatchOpAdd)
            && op.entity_proto().is_empty()
            && op.entity_proto_type().is_empty()
            && !op.entity_properties().is_empty()
        {
            let owned_key;
            let (entity_type, id, canonical_key) = match preparsed_key {
                Some(parts) => parts,
                None => {
                    let (et, eid, k) = Self::op_entity_key_parts(&op)?;
                    owned_key = k;
                    (et, eid, owned_key.as_str())
                }
            };
            let props = op.entity_properties();
            let prop_len = props.len();
            let can_store_lazy = match self.records.get(canonical_key) {
                // A record with a pending optimistic edit takes the eager path,
                // which rebases the server fields under the edit.
                _ if !self.applying_optimistic && self.rollback_stack.has_entity(canonical_key) => {
                    false
                }
                None => true,
                Some(existing) => {
                    // A wire-backed record takes the eager path, where the
                    // properties overlay its message.
                    existing.proto_bytes.is_empty()
                        && !existing.is_wire_backed()
                        && existing.fields.keys().all(|k| props.get(k.as_str()).is_some())
                        && match &existing.lazy_props {
                            None => true,
                            Some(prev_lazy) => prev_lazy.op_view().map_or(true, |prev_op| {
                                prev_op.entity_properties().iter().all(|(k, _)| {
                                    props.get(k.to_str().unwrap_or_default()).is_some()
                                })
                            }),
                        }
                }
            };
            if can_store_lazy {
                let lazy = LazyEntityProps::new(std::sync::Arc::clone(delta), op_index);
                let (version, updated_at_ms) = if let Some(rec) =
                    self.records.get_mut(canonical_key)
                {
                    rec.fields.clear();
                    rec.typed_fields.clear();
                    rec.lazy_props = Some(lazy);
                    rec.version += 1;
                    (rec.version as u32, rec.updated_at_ms)
                } else {
                    let mut rec = EntityRecord::new(entity_type.to_string(), id.to_string());
                    rec.lazy_props = Some(lazy);
                    rec.version = 2; // matches `EntityRecord::new` (1) + `set_entity_typed` (+= 1)
                    let v = rec.version as u32;
                    let u = rec.updated_at_ms;
                    self.records.insert(canonical_key.to_string(), rec);
                    (v, u)
                };
                self.update_descriptor_meta(canonical_key, version, prop_len as u32, updated_at_ms);
                return Ok(());
            }
            return self.apply_patch_op_with_key(op, Some((entity_type, id, canonical_key)));
        }
        self.apply_patch_op_with_key(op, preparsed_key)
    }

    /// Whether `op` targets an entity: it names an `entity_id` or an
    /// `entity_type` (an op with only one of the two is a malformed entity op,
    /// not a state op).
    pub(crate) fn is_entity_op(op: &::layout_rust_proto::StatePatchOperationView<'_>) -> bool {
        !op.entity_id().is_empty() || !op.entity_type().is_empty()
    }

    pub fn apply_patch_op(
        &mut self,
        op: ::layout_rust_proto::StatePatchOperationView<'_>,
    ) -> Result<(), String> {
        self.apply_patch_op_with_key(op, None)
    }

    pub fn apply_patch_op_with_key(
        &mut self,
        op: ::layout_rust_proto::StatePatchOperationView<'_>,
        preparsed_key: Option<(&str, &str, &str)>,
    ) -> Result<(), String> {
        let verb = op.op();

        // Scope 1: Global Entity, addressed by its explicit (type, id).
        if Self::is_entity_op(&op) {
            let owned_key;
            let (entity_type, id, key) = match preparsed_key {
                Some(parts) => parts,
                None => {
                    let (et, eid, k) = Self::op_entity_key_parts(&op)?;
                    owned_key = k;
                    (et, eid, owned_key.as_str())
                }
            };
            match verb {
                proto::PatchOpType::PatchOpReplace | proto::PatchOpType::PatchOpAdd => {
                    let has_proto =
                        !op.entity_proto().is_empty() || !op.entity_proto_type().is_empty();
                    match has_proto.then(|| crate::proto_schema::op_message(&op)).flatten() {
                        Some(schema) => self.apply_entity_wire(
                            key,
                            &schema,
                            op.entity_proto(),
                            verb == proto::PatchOpType::PatchOpAdd,
                        ),
                        None if !op.entity_proto().is_empty() => {
                            self.set_entity_proto(key, op.entity_proto().to_vec());
                        }
                        None => {}
                    }
                    let mut fields = HashMap::new();
                    for (k, v) in op.entity_properties() {
                        fields.insert(k.to_string(), literal_value_to_evaluated(&v));
                    }
                    if fields.is_empty() && !op.path().is_empty() {
                        let field_name =
                            op.path().to_str().unwrap_or_default().trim_start_matches('/');
                        fields.insert(field_name.to_string(), patch_op_value_to_evaluated(&op));
                    }
                    if !fields.is_empty() {
                        self.set_entity_typed(entity_type, id, fields);
                    }
                }
                proto::PatchOpType::PatchOpRemove => {
                    if !op.path().is_empty() {
                        let field_name =
                            op.path().to_str().unwrap_or_default().trim_start_matches('/');
                        if let Some(rec) = self.records.get_mut(key) {
                            rec.materialize_lazy_in_place();
                            rec.remove_field(field_name);
                            rec.version += 1;
                            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
                        }
                    } else {
                        self.delete_entity(key);
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        // Scope 2: Global EntitySet ID
        let set_id = op.set_id();
        if !set_id.is_empty() {
            let sid = set_id.to_str().unwrap_or_default();
            let mut ids = Vec::with_capacity(op.entity_ids().len());
            for eid in op.entity_ids() {
                ids.push(eid.to_str().unwrap_or_default().to_string());
            }
            let fallback_id = patch_op_value_to_string(&op);
            if ids.is_empty() && !fallback_id.is_empty() {
                ids.push(fallback_id);
            }
            // Set members are canonical `type:id` record keys; a bare id
            // would name no record, so the whole op is refused.
            if let Some(bare) = ids.iter().find(|id| !id.contains(':')) {
                return Err(format!(
                    "set '{sid}' op lists '{bare}', which is not a `type:id` entity key"
                ));
            }

            match verb {
                proto::PatchOpType::PatchOpAdd => {
                    self.patch_set_add(sid, ids, false);
                }
                proto::PatchOpType::PatchOpRemove => {
                    self.patch_set_remove(sid, &ids);
                }
                proto::PatchOpType::PatchOpReplace => {
                    self.patch_set_replace(sid, ids);
                }
                proto::PatchOpType::PatchOpMove => {
                    let from_id = op.from_path().to_str().unwrap_or_default();
                    if let Some(target) = ids.first() {
                        self.patch_set_move(sid, from_id, target);
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        // Scope 3, 4, 5: State / Session / Storage Path string fallbacks
        let state_path = op.state_path();
        if !state_path.is_empty() {
            let sp = state_path.to_str().unwrap_or_default().trim_start_matches('/');
            let val = patch_op_value_to_string(&op);
            self.set_entity_field("state", sp, &val);
            return Ok(());
        }

        let session_path = op.session_path();
        if !session_path.is_empty() {
            let sp = session_path.to_str().unwrap_or_default().trim_start_matches('/');
            let val = patch_op_value_to_string(&op);
            self.set_entity_field("session", sp, &val);
            return Ok(());
        }

        let storage_path = op.storage_path();
        if !storage_path.is_empty() {
            let sp = storage_path.to_str().unwrap_or_default().trim_start_matches('/');
            let val = patch_op_value_to_string(&op);
            self.set_entity_field("storage", sp, &val);
            return Ok(());
        }

        let legacy_path = op.path();
        if !legacy_path.is_empty() {
            let lp = legacy_path.to_str().unwrap_or_default().trim_start_matches('/');
            let val = patch_op_value_to_string(&op);
            self.set_entity_field("state", lp, &val);
        }

        Ok(())
    }

    // =========================================================================
    // Optimistic Mutation & Rollback Lifecycle
    // =========================================================================

    pub fn push_rollback_entries(&mut self, rollback_id: String, entries: Vec<RollbackEntry>) {
        if !rollback_id.is_empty() {
            self.rollback_stack.push_frame(rollback_id, entries);
        }
    }

    pub fn apply_optimistic_mutation(
        &mut self,
        rollback_id: &str,
        delta: &proto::StateDelta,
    ) -> Result<(), String> {
        let mut rollback_entries = Vec::new();

        for op in delta.operations() {
            if Self::is_entity_op(&op) {
                let key = Self::op_entity_key(&op)?;
                let prev = self.records.get(&key).cloned();
                rollback_entries.push(RollbackEntry::EntityPrevious { key, previous: prev });
            }

            let set_id = op.set_id();
            if !set_id.is_empty() {
                let sid = set_id.to_str().unwrap_or_default();
                let prev = self.sets.get(sid).cloned();
                rollback_entries
                    .push(RollbackEntry::SetPrevious { set_id: sid.to_string(), previous: prev });
            }
        }

        self.applying_optimistic = true;
        let applied = self.apply_state_delta_proto(delta);
        self.applying_optimistic = false;
        applied?;
        self.rollback_stack.push_frame(rollback_id.to_string(), rollback_entries);

        if let Some(ref cb) = self.host_delta_callback {
            if let Ok(serialized) = delta.serialize() {
                cb(&serialized);
            }
        }
        Ok(())
    }

    pub fn commit_mutation(&mut self, rollback_id: &str) -> bool {
        let committed = self.rollback_stack.commit(rollback_id);
        if committed {
            if let Some(ref cb) = self.host_finalize_callback {
                cb(rollback_id, true);
            }
        }
        committed
    }

    pub fn rollback_mutation(&mut self, rollback_id: &str) -> bool {
        self.rollback_mutation_with_dirty_sets(rollback_id).is_some()
    }

    /// Pops and restores the rollback frame for `rollback_id`, returning the IDs of all
    /// `EntitySet`s that contained any restored entity or were directly restored.
    pub fn rollback_mutation_with_dirty_sets(&mut self, rollback_id: &str) -> Option<Vec<String>> {
        if let Some(frame) = self.rollback_stack.pop_frame(rollback_id) {
            self.mutation_epoch = self.mutation_epoch.wrapping_add(1);
            let mut dirty_sets = HashSet::new();
            for entry in frame.entries {
                match entry {
                    RollbackEntry::EntityPrevious { key, previous } => {
                        self.extend_sets_containing(&key, &mut dirty_sets);
                        if let Some(prev_rec) = previous {
                            self.records.insert(key.clone(), prev_rec.clone());
                            self.update_descriptor(&key, &prev_rec);
                        } else {
                            self.delete_entity(&key);
                        }
                        self.extend_sets_containing(&key, &mut dirty_sets);
                    }
                    RollbackEntry::SetPrevious { set_id, previous } => {
                        dirty_sets.insert(set_id.clone());
                        if let Some(prev_set) = previous {
                            self.set_set(&set_id, prev_set);
                        } else if let Some(removed) = self.sets.remove(&set_id) {
                            self.unregister_set_items_index(&set_id, &removed.item_ids);
                        }
                    }
                    RollbackEntry::StatePrevious { key, previous } => {
                        if let Some(val) = previous {
                            self.set_entity_field("state", &key, &val);
                        }
                    }
                }
            }
            if let Some(ref cb) = self.host_finalize_callback {
                cb(rollback_id, false);
            }
            return Some(dirty_sets.into_iter().collect());
        }
        None
    }
}
