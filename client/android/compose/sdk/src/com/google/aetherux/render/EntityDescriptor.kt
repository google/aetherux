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

@file:Suppress("PackageName")

package com.google.aetherux.render

import java.nio.ByteBuffer
import java.nio.ByteOrder

/*
 * Reader for the native EntityArena descriptor slab.
 *
 * [DirectJniBridge.nativeEntityArenaGetDirectBuffer] hands back a
 * `DirectByteBuffer` that aliases Rust-owned memory directly -- no copy, and no
 * lock. Rust mutates that memory under an `RwLock` this side of the boundary
 * knows nothing about, so a naive read can observe a struct halfway through an
 * update: a `version` from before a write paired with an `updatedAtMs` from
 * after it, which is worse than either value alone because it looks valid.
 *
 * The two sides therefore agree on a **seqlock**. Every 32-byte slot carries a
 * sequence counter that the Rust writer drives:
 *
 * ```
 *   writer                                  reader
 *   ------                                  ------
 *   seq <- seq | 1   (odd: "in progress")   load seq; odd? -> retry
 *   write payload                           read payload
 *   seq <- seq + 1   (even: "stable")       load seq; changed? -> retry
 * ```
 *
 * A reader that sees an odd counter, or sees the counter move between its two
 * samples, overlapped a write and must discard what it read. The counter only
 * ever increases and is never reset -- not even when the slab is reinitialized
 * -- so "unchanged" genuinely means "no write happened in between".
 *
 * The writer is [`EntityArena::store_descriptor`] in
 * `core/src/entity_arena.rs`, which is the only code allowed to touch this
 * memory.
 *
 * ## Byte layout
 *
 * These offsets mirror `CEntityDescriptor` in `core/src/entity_arena.rs` and
 * **must be changed in lockstep with it** (and with the Swift reader). There is
 * no runtime check that they still agree; getting them wrong yields plausible
 * garbage rather than an error.
 *
 * | offset | type  | field         |
 * |--------|-------|---------------|
 * | 0      | u64   | `keyHash`     |
 * | 8      | u32   | `version`     |
 * | 12     | u32   | `flags`       |
 * | 16     | u32   | `fieldCount`  |
 * | 20     | u32   | `seq`         |
 * | 24     | u64   | `updatedAtMs` |
 *
 * ## Slot reuse and the slab generation
 *
 * A slot is not owned by one key forever:
 * - Deleting (or evicting) an entity leaves its slot as a tombstone: the same `keyHash` with
 *   [ENTITY_DESCRIPTOR_FLAG_DELETED] set. Re-inserting the same key revives that same slot.
 * - A later insert of a *different* key may reuse the tombstone. The slot's `keyHash` then changes
 *   (and its `seq` moves, as for any write). A cached slot index is therefore only a hint: always
 *   compare [EntityDescriptor.keyHash] with the key you are looking for.
 * - At most one slot carries a given `keyHash` (barring a 64-bit hash collision), so the first
 *   match [findDescriptor] returns is the key's only slot, live or tombstoned.
 * - When tombstones pile up, or live entities outgrow the slab, Rust rebuilds the slab: every
 *   descriptor may move, and the slab may grow (its length changes; its address does not). Each
 *   rebuild changes [DirectJniBridge.nativeEntityArenaGetSlabGeneration]. A buffer or slot index
 *   taken under an older generation must be re-fetched; [EntityDescriptorSlab] does that.
 * - Rust never overwrites a live descriptor to make room. At the 65,536-slot maximum, a new key
 *   that finds no free slot gets no descriptor at all (its record still lives in the arena), so
 *   [findDescriptor] reports it as not found.
 *
 * ## Limitations
 *
 * `ByteBuffer` has no volatile-read accessors on the Android API levels this
 * SDK targets, so the JIT is in principle free to cache a load across the retry
 * loop. In practice the two `seq` reads straddle the payload reads and are not
 * provably redundant, and the bounded attempt count means a pathological
 * miscompile degrades to "returns null" rather than "spins forever". Treat a
 * null return as "unavailable right now", never as "slot is empty".
 */

/** Size of one `CEntityDescriptor` record, in bytes. */
const val ENTITY_DESCRIPTOR_BYTES: Int = 32

/** Byte offset of `key_hash` within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_KEY_HASH: Int = 0

/** Byte offset of `version` within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_VERSION: Int = 8

/** Byte offset of `flags` within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_FLAGS: Int = 12

/** Byte offset of `field_count` within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_FIELD_COUNT: Int = 16

/** Byte offset of the seqlock counter within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_SEQ: Int = 20

/** Byte offset of `updated_at_ms` within a descriptor. */
const val ENTITY_DESCRIPTOR_OFFSET_UPDATED_AT_MS: Int = 24

/** `flags` bit set by Rust when the entity behind a slot was deleted. */
const val ENTITY_DESCRIPTOR_FLAG_DELETED: Int = 1

/**
 * How many times [readDescriptor] will retry before giving up.
 *
 * Each retry costs a handful of loads, and a writer holds a slot odd for only the five stores it
 * takes to publish a payload, so losing sixteen races in a row means something is wrong (a wedged
 * writer, or a slot left odd by a crashed one) rather than that the caller was unlucky. Failing
 * closed keeps a broken writer from hanging the UI thread.
 */
const val ENTITY_DESCRIPTOR_MAX_READ_ATTEMPTS: Int = 16

/**
 * A coherent snapshot of one descriptor slot.
 *
 * Every instance was read under a completed seqlock transaction: the payload fields all come from
 * the same version of the slot. Note that this says nothing about *freshness* -- the slot may have
 * been rewritten immediately after the read returned.
 *
 * @property keyHash FNV-1a 64-bit hash of `"<entityType>:<id>"`, or `0` if the slot is unoccupied.
 *   Unsigned in Rust; compare for equality rather than ordering.
 * @property version The entity's mutation counter, truncated to 32 bits.
 * @property flags Bit field; see [ENTITY_DESCRIPTOR_FLAG_DELETED].
 * @property fieldCount Number of string fields on the entity record.
 * @property seq The (even) seqlock counter this snapshot was taken at. Exposed so a caller can
 *   cheaply tell whether a slot changed since a previous read without re-reading the payload.
 * @property updatedAtMs Wall-clock millis of the entity's last mutation.
 */
data class EntityDescriptor(
  val keyHash: Long,
  val version: Int,
  val flags: Int,
  val fieldCount: Int,
  val seq: Int,
  val updatedAtMs: Long,
) {
  /** True when no entity currently occupies this slot. */
  val isEmpty: Boolean
    get() = keyHash == 0L

  /** True when the entity behind this slot was deleted. */
  val isDeleted: Boolean
    get() = (flags and ENTITY_DESCRIPTOR_FLAG_DELETED) != 0
}

/**
 * Reads slot [slot] out of the native descriptor slab, retrying past writes.
 *
 * Implements the reader half of the seqlock documented at the top of this file.
 *
 * @param buf The slab from [DirectJniBridge.nativeEntityArenaGetDirectBuffer]. Its byte order is
 *   forced to the platform's, since it aliases memory written by native code rather than a wire
 *   format. Only absolute gets are used, so the buffer's position is left untouched and concurrent
 *   readers do not interfere.
 * @param slot Zero-based slot index.
 * @return A coherent snapshot, or `null` if [slot] is out of range or the read lost
 *   [ENTITY_DESCRIPTOR_MAX_READ_ATTEMPTS] races against the writer. A null return means
 *   "unavailable", *not* "empty" -- check [EntityDescriptor.isEmpty] for that.
 */
@Volatile private var seqlockFenceSink: Int = 0

@Suppress("NOTHING_TO_INLINE")
private inline fun loadLoadFence() {
  if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
    java.lang.invoke.VarHandle.loadLoadFence()
  } else {
    // Reading a volatile field establishes a JMM LoadLoad + LoadStore acquire fence on pre-API 33.
    @Suppress("UNUSED_VARIABLE") val fence = seqlockFenceSink
  }
}

fun readDescriptor(buf: ByteBuffer, slot: Int): EntityDescriptor? {
  // Range-check the slot *before* scaling it. Checking the byte offset instead
  // would be checking a value that `slot * 32` may already have overflowed back
  // into a plausible-looking one.
  if (slot < 0 || slot >= descriptorSlotCount(buf)) return null
  val base = slot * ENTITY_DESCRIPTOR_BYTES

  // Never mutate byte order on the shared ByteBuffer instance across concurrent readers.
  val slab =
    if (buf.order() == ByteOrder.nativeOrder()) {
      buf
    } else {
      buf.duplicate().order(ByteOrder.nativeOrder())
    }

  var attempt = 0
  while (attempt < ENTITY_DESCRIPTOR_MAX_READ_ATTEMPTS) {
    attempt++

    val seqBefore = slab.getInt(base + ENTITY_DESCRIPTOR_OFFSET_SEQ)
    // Odd means a writer is inside the slot right now.
    if (seqBefore and 1 != 0) continue

    // Ensure payload loads cannot be speculatively hoisted before seqBefore on ARM64.
    loadLoadFence()

    val keyHash = slab.getLong(base + ENTITY_DESCRIPTOR_OFFSET_KEY_HASH)
    val version = slab.getInt(base + ENTITY_DESCRIPTOR_OFFSET_VERSION)
    val flags = slab.getInt(base + ENTITY_DESCRIPTOR_OFFSET_FLAGS)
    val fieldCount = slab.getInt(base + ENTITY_DESCRIPTOR_OFFSET_FIELD_COUNT)
    val updatedAtMs = slab.getLong(base + ENTITY_DESCRIPTOR_OFFSET_UPDATED_AT_MS)

    // Ensure seqAfter load cannot be speculatively hoisted above any payload load on ARM64.
    loadLoadFence()

    // A writer that started and finished while the payload was being read
    // leaves the counter even again, but two higher -- so compare values, not
    // parity.
    val seqAfter = slab.getInt(base + ENTITY_DESCRIPTOR_OFFSET_SEQ)
    if (seqAfter != seqBefore) continue

    return EntityDescriptor(
      keyHash = keyHash,
      version = version,
      flags = flags,
      fieldCount = fieldCount,
      seq = seqBefore,
      updatedAtMs = updatedAtMs,
    )
  }
  return null
}

/**
 * Number of descriptor slots the slab [buf] can hold.
 *
 * Saves callers from hard-coding the `/ 32` and from having to know that the native capacity is
 * adaptive.
 */
fun descriptorSlotCount(buf: ByteBuffer): Int = buf.capacity() / ENTITY_DESCRIPTOR_BYTES

/**
 * Locates the slot holding [entityKey], or `null` if it is not resident.
 *
 * This is a plain forward scan rather than a replay of Rust's open-addressed probe sequence.
 * Reproducing the probe would mean reproducing its start index, `(hash as usize) % capacity`, and
 * `as usize` truncates the 64-bit hash to 32 bits on a 32-bit ABI such as `armeabi-v7a` -- so the
 * same key would probe from two different places depending on the target, and a mismatch would
 * silently report "not found" rather than fail. Scanning is immune to that, and this is a
 * diagnostic-grade helper, not a hot path; the hot path reads a slot it already knows.
 *
 * Slots that are mid-write are skipped rather than retried: a lookup that cannot make up its mind
 * is less useful than one that reports "not found" and is retried wholesale by the caller.
 */
fun findDescriptor(buf: ByteBuffer, entityKey: String): EntityDescriptor? {
  val hash = entityKeyHash(entityKey)
  for (slot in 0 until descriptorSlotCount(buf)) {
    val descriptor = readDescriptor(buf, slot) ?: continue
    if (descriptor.keyHash == hash) return descriptor
  }
  return null
}

/**
 * FNV-1a 64-bit hash of an entity key, mirroring `fnv1a_hash_64` in `core/src/entity_arena.rs`.
 *
 * Kotlin has no unsigned `Long`, but FNV-1a is only multiplies and xors, whose two's-complement bit
 * patterns are identical to the unsigned ones, so the result matches Rust bit for bit.
 */
fun entityKeyHash(key: String): Long {
  var hash = -0x340d631b7bdddcdbL // 0xcbf29ce484222325
  for (byte in key.toByteArray(Charsets.UTF_8)) {
    hash = (hash xor (byte.toLong() and 0xffL)) * 0x100000001b3L
  }
  return hash
}

/**
 * A descriptor slab handle that follows the native slab across rebuilds.
 *
 * The slab's address is fixed, but a rebuild (compaction or growth, see the file header) moves
 * descriptors and may change the slab length, and a `DirectByteBuffer` cannot change its own
 * capacity. This caches the buffer together with the slab generation it was fetched under, and
 * re-fetches it whenever the generation moves.
 *
 * Safe to share between threads: the cached pair is immutable and published through a volatile
 * field, and a stale pair only costs a redundant re-fetch.
 *
 * @param fetchBuffer Returns the current slab, e.g.
 *   [DirectJniBridge.nativeEntityArenaGetDirectBuffer].
 * @param fetchGeneration Returns the current slab generation, e.g.
 *   [DirectJniBridge.nativeEntityArenaGetSlabGeneration].
 */
class EntityDescriptorSlab(
  private val fetchBuffer: () -> ByteBuffer?,
  private val fetchGeneration: () -> Long,
) {
  private class Snapshot(val generation: Long, val buffer: ByteBuffer)

  @Volatile private var snapshot: Snapshot? = null

  /** The current slab, re-fetched if the generation changed since it was last fetched. */
  fun buffer(): ByteBuffer? = bufferFor(fetchGeneration())

  /**
   * [findDescriptor] against the current slab, repeated if the slab was rebuilt mid-scan (a rebuild
   * moves descriptors, so a scan that straddled one may have missed the key).
   *
   * @return The key's descriptor (check [EntityDescriptor.isDeleted]), or `null` if it is not
   *   resident or the slab kept changing for [ENTITY_DESCRIPTOR_MAX_READ_ATTEMPTS] attempts.
   */
  fun find(entityKey: String): EntityDescriptor? {
    repeat(ENTITY_DESCRIPTOR_MAX_READ_ATTEMPTS) {
      val generation = fetchGeneration()
      val buf = bufferFor(generation) ?: return null
      val found = findDescriptor(buf, entityKey)
      if (fetchGeneration() == generation) return found
    }
    return null
  }

  private fun bufferFor(generation: Long): ByteBuffer? {
    val cached = snapshot
    if (cached != null && cached.generation == generation) return cached.buffer
    // Fetched after `generation` was read, so the buffer is at least that new. If a rebuild landed
    // in between, the pair is labelled older than it is and the next call re-fetches.
    val fresh = fetchBuffer() ?: return null
    snapshot = Snapshot(generation, fresh)
    return fresh
  }

  companion object {
    /** A handle on the live native slab. */
    @JvmStatic
    fun native(): EntityDescriptorSlab =
      EntityDescriptorSlab(
        fetchBuffer = { DirectJniBridge.nativeEntityArenaGetDirectBuffer() },
        fetchGeneration = { DirectJniBridge.nativeEntityArenaGetSlabGeneration() },
      )
  }
}
