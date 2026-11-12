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

/**
 * Keeps an entity set in a [StateStore] in step with an app-owned list, sending only what changed.
 *
 * The app hands over its whole list on every update -- the way it would pass a list to a keyed
 * `LazyColumn` -- and [diff] works out the serialized `StateDelta`:
 * - **Entities.** A key the store has not seen is written with all of its properties. A key it has
 *   seen is skipped when the item is the same (`==`, so shared instances cost one reference
 *   compare); otherwise only the properties whose values changed are written.
 * - **Membership and order.** No set op when the key sequence is unchanged; `ADD` for a pure tail
 *   append; `REMOVE` for a pure removal when listing the removed keys is no larger than listing the
 *   survivors; otherwise one `REPLACE` with the new key sequence, which the repeater reconciles by
 *   key (moved items keep their nodes).
 * - **Eviction.** Entities whose keys left the list are deleted from the store and forgotten here,
 *   so nothing is retained for keys that may never return, and a key that does return is written in
 *   full.
 *
 * Property values are `String`, `Boolean` or `Number` (sent as a double), the scalar `LiteralValue`
 * kinds. The delta is encoded here directly (the SDK carries no protobuf runtime).
 *
 * Not thread-safe: call from the thread that applies the deltas.
 *
 * @param setId the entity set the repeater reads (`RepeaterInfo.items_state_key`), e.g.
 *   `"set:rows"`.
 * @param entityType the entity type of every item (`"row"` gives record keys `row:<id>`).
 * @param keyOf the item's bare entity id (unique within the list, never containing `':'`).
 * @param propertiesOf the item's entity properties. Called only for new or changed items.
 */
class KeyedEntityListSync<T : Any>
private constructor(
  private val setId: String,
  private val entityType: String,
  private val keyOf: (T) -> String,
  private val propertiesOf: ((T) -> Map<String, Any>)?,
  private val encodeDiff: (KeyedEntityListSync<T>.PropertyWriter.(item: T, prev: T?) -> Unit)?,
  private val recordStatsByDefault: Boolean,
) {
  /** Creates a [KeyedEntityListSync] that extracts entity properties via [propertiesOf]. */
  constructor(
    setId: String,
    entityType: String,
    keyOf: (T) -> String,
    propertiesOf: (T) -> Map<String, Any>,
  ) : this(
    setId = setId,
    entityType = entityType,
    keyOf = keyOf,
    propertiesOf = propertiesOf,
    encodeDiff = null,
    recordStatsByDefault = true,
  )

  /**
   * Creates a zero-allocation [KeyedEntityListSync] that writes new or changed properties directly
   * into the `StateDelta` buffer via [PropertyWriter] without allocating a `Map` per row.
   */
  constructor(
    setId: String,
    entityType: String,
    keyOf: (T) -> String,
    recordStats: Boolean = false,
    encodeDiff: KeyedEntityListSync<T>.PropertyWriter.(item: T, prev: T?) -> Unit,
  ) : this(
    setId = setId,
    entityType = entityType,
    keyOf = keyOf,
    propertiesOf = null,
    encodeDiff = encodeDiff,
    recordStatsByDefault = recordStats,
  )

  /** The kind of set op a [diff] emitted, for callers and tests. */
  enum class SetChange {
    NONE,
    ADD,
    REMOVE,
    REPLACE,
  }

  /** What the last [diff] produced. */
  class Stats {
    var setChange: SetChange = SetChange.NONE
      internal set

    var entitiesWritten: Int = 0
      internal set

    var entitiesDeleted: Int = 0
      internal set

    /** Property names written per entity in the last diff, keyed by bare entity id. */
    val writtenProperties: MutableMap<String, Set<String>> = LinkedHashMap()

    /** The set op's record keys (`type:id`), in order. */
    val setKeys: MutableList<String> = ArrayList()
  }

  /**
   * Zero-allocation writer for encoding entity properties directly into the `StateDelta` buffer
   * without allocating an intermediate `Map<String, Any>` or boxing primitives per row.
   */
  inner class PropertyWriter internal constructor() {
    internal var propsWritten = 0
    internal var recordNames = false
    internal val scratchNames = LinkedHashSet<String>(8)

    internal fun reset(recordStats: Boolean) {
      propsWritten = 0
      recordNames = recordStats
      if (recordStats) scratchNames.clear()
    }

    fun putString(name: String, value: String) {
      val entryLenPos = deltaBuf.beginSubmessage(TAG_OP_ENTITY_PROPERTIES)
      deltaBuf.writeStringField(TAG_MAP_KEY, name)
      val valLenPos = deltaBuf.beginSubmessage(TAG_MAP_VALUE)
      deltaBuf.writeStringField(TAG_LITERAL_STRING, value)
      deltaBuf.endSubmessage(valLenPos)
      deltaBuf.endSubmessage(entryLenPos)
      propsWritten++
      if (recordNames) scratchNames.add(name)
    }

    fun putInt(name: String, value: Int) = putDouble(name, value.toDouble())

    fun putLong(name: String, value: Long) = putDouble(name, value.toDouble())

    fun putDouble(name: String, value: Double) {
      val entryLenPos = deltaBuf.beginSubmessage(TAG_OP_ENTITY_PROPERTIES)
      deltaBuf.writeStringField(TAG_MAP_KEY, name)
      deltaBuf.writeMapDoubleValue(java.lang.Double.doubleToRawLongBits(value))
      deltaBuf.endSubmessage(entryLenPos)
      propsWritten++
      if (recordNames) scratchNames.add(name)
    }

    fun putBoolean(name: String, value: Boolean) {
      val entryLenPos = deltaBuf.beginSubmessage(TAG_OP_ENTITY_PROPERTIES)
      deltaBuf.writeStringField(TAG_MAP_KEY, name)
      deltaBuf.writeMapBoolValue(value)
      deltaBuf.endSubmessage(entryLenPos)
      propsWritten++
      if (recordNames) scratchNames.add(name)
    }
  }

  private var prevKeys: List<String> = emptyList()
  private var prevItems = ArrayList<T>()
  private var prevByKey = HashMap<String, T>()
  private var scratchByKey = HashMap<String, T>()
  private val setIdFieldBytes = encodeLenFieldBytes(OP_SET_ID, setId.toByteArray(Charsets.UTF_8))
  private val entityTypeFieldBytes =
    encodeLenFieldBytes(OP_ENTITY_TYPE, entityType.toByteArray(Charsets.UTF_8))
  private val entityPrefixBytes = "$entityType:".toByteArray(Charsets.UTF_8)
  private val deltaBuf = ProtoBuf(16384)
  private val propWriter = PropertyWriter()
  private var cachedPropKeys: Set<String>? = null

  /** Details of the last [diff]. */
  val lastStats = Stats()

  /** The number of items currently tracked (the last list passed to [diff] or [reset]). */
  val size: Int
    get() = prevKeys.size

  /**
   * Records [items] as already present in the store (for example after a mount that wrote them with
   * the layout), without producing a delta.
   */
  fun reset(items: List<T>) {
    prevByKey.clear()
    val n = items.size
    val keys = ArrayList<String>(n)
    val snapshot = ArrayList<T>(n)
    for (i in 0 until n) {
      val item = items[i]
      val key = keyOf(item)
      keys.add(key)
      snapshot.add(item)
      prevByKey[key] = item
    }
    prevKeys = keys
    prevItems = snapshot
  }

  /** Forgets everything; the next [diff] writes every item in full. */
  fun clear() {
    prevByKey.clear()
    scratchByKey.clear()
    prevKeys = emptyList()
    prevItems = ArrayList()
  }

  /**
   * Applies the delta for [items] to [store]; returns whether anything changed (the caller then
   * notifies the viewport of [setId], e.g. via `UiViewportState.applyChangedKeys`).
   */
  fun sync(store: StateStore, items: List<T>): Boolean {
    val bytes = diffInternal(items, recordStats = false) ?: return false
    store.applyStateDelta(bytes)
    return true
  }

  /**
   * The serialized `StateDelta` that turns the store's copy of the previous list into [items], or
   * null when nothing changed. Updates the tracked list as if the delta were applied.
   */
  fun diff(items: List<T>): ByteArray? = diffInternal(items, recordStats = recordStatsByDefault)

  private fun diffInternal(items: List<T>, recordStats: Boolean): ByteArray? {
    val stats = lastStats
    stats.setChange = SetChange.NONE
    stats.entitiesWritten = 0
    stats.entitiesDeleted = 0
    if (stats.writtenProperties.isNotEmpty()) stats.writtenProperties.clear()
    if (stats.setKeys.isNotEmpty()) stats.setKeys.clear()

    val delta = deltaBuf.apply { reset() }
    val n = items.size
    val oldKeys = prevKeys
    val oldItems = prevItems

    // Fast path for in-place list updates (same length and identical key sequence, e.g. updating
    // every 10th row or an unchanged list): avoids allocating/populating a new HashMap and skips
    // keyOf(item) on referentially identical items.
    if (n > 0 && n == oldKeys.size && n == oldItems.size) {
      var mismatchIdx = -1
      var anyRefChanged = false
      for (i in 0 until n) {
        val item = items[i]
        val prev = oldItems[i]
        if (prev === item) continue
        val key = keyOf(item)
        if (key != oldKeys[i]) {
          mismatchIdx = i
          break
        }
        anyRefChanged = true
        if (prev != item) {
          encodeEntityDiff(delta, key, item, prev, recordStats)
        }
        prevByKey[key] = item
      }
      if (mismatchIdx == -1) {
        if (anyRefChanged) {
          for (i in 0 until n) oldItems[i] = items[i]
        }
        return if (delta.len == 0) null else delta.toByteArray()
      }
      // Key sequence diverged at mismatchIdx: reset delta and fall through to general path.
      delta.reset()
      stats.entitiesWritten = 0
      if (stats.writtenProperties.isNotEmpty()) stats.writtenProperties.clear()
      for (i in 0 until mismatchIdx) {
        prevByKey[oldKeys[i]] = oldItems[i]
      }
    }

    val nextKeys = ArrayList<String>(n)
    val nextItems = ArrayList<T>(n)
    val nextByKey = scratchByKey.apply { clear() }

    for (i in 0 until n) {
      val item = items[i]
      nextItems.add(item)
      if (i < oldItems.size && oldItems[i] === item) {
        val key = oldKeys[i]
        nextKeys.add(key)
        nextByKey[key] = item
        continue
      }
      val key = keyOf(item)
      nextKeys.add(key)
      nextByKey[key] = item
      val prev = prevByKey[key]
      if (prev == null) {
        encodeEntityDiff(delta, key, item, null, recordStats)
      } else if (prev != item) {
        encodeEntityDiff(delta, key, item, prev, recordStats)
      }
    }

    val removed =
      if (oldKeys.isEmpty()) {
        emptyList()
      } else {
        ArrayList<String>().also { list ->
          for (i in 0 until oldKeys.size) {
            val key = oldKeys[i]
            if (!nextByKey.containsKey(key)) list.add(key)
          }
        }
      }
    writeSetOp(delta, oldKeys, nextKeys, removed, recordStats)
    // Delete after the membership op so the set never names a record that is gone.
    for (i in 0 until removed.size) {
      val key = removed[i]
      val opLenPos = delta.beginSubmessage(TAG_DELTA_OPERATIONS)
      delta.writeVarintField(TAG_OP_FIELD, PATCH_OP_REMOVE.toLong())
      delta.writeStringField(TAG_OP_ENTITY_ID, key)
      delta.write(entityTypeFieldBytes, 0, entityTypeFieldBytes.size)
      delta.endSubmessage(opLenPos)
      stats.entitiesDeleted++
    }

    prevKeys = nextKeys
    prevItems = nextItems
    scratchByKey = prevByKey
    prevByKey = nextByKey
    return if (delta.len == 0) null else delta.toByteArray()
  }

  private fun encodeEntityDiff(
    delta: ProtoBuf,
    key: String,
    item: T,
    prev: T?,
    recordStats: Boolean,
  ) {
    val customEncoder = encodeDiff
    if (customEncoder != null) {
      val opStart = delta.len
      val opLenPos = delta.beginSubmessage(TAG_DELTA_OPERATIONS)
      delta.writeVarintField(TAG_OP_FIELD, PATCH_OP_REPLACE.toLong())
      delta.writeStringField(TAG_OP_ENTITY_ID, key)
      val writer = propWriter.apply { reset(recordStats) }
      writer.customEncoder(item, prev)
      if (writer.propsWritten == 0) {
        delta.len = opStart
        return
      }
      delta.write(entityTypeFieldBytes, 0, entityTypeFieldBytes.size)
      delta.endSubmessage(opLenPos)
      lastStats.entitiesWritten++
      if (recordStats) {
        val names = writer.scratchNames
        val cached = cachedPropKeys
        val keySet =
          if (cached != null && cached == names) {
            cached
          } else {
            LinkedHashSet(names).also { cachedPropKeys = it }
          }
        lastStats.writtenProperties[key] = keySet
      }
      return
    }

    val propsFn = propertiesOf ?: return
    if (prev == null) {
      writeEntityOp(delta, key, propsFn(item), recordStats)
    } else {
      val before = propsFn(prev)
      var changed: LinkedHashMap<String, Any>? = null
      for ((name, value) in propsFn(item)) {
        if (before[name] != value) {
          (changed ?: LinkedHashMap<String, Any>().also { changed = it })[name] = value
        }
      }
      changed?.let { writeEntityOp(delta, key, it, recordStats) }
    }
  }

  private fun writeEntityOp(
    delta: ProtoBuf,
    key: String,
    props: Map<String, Any>,
    recordStats: Boolean,
  ) {
    val opLenPos = delta.beginSubmessage(TAG_DELTA_OPERATIONS)
    delta.writeVarintField(TAG_OP_FIELD, PATCH_OP_REPLACE.toLong())
    delta.writeStringField(TAG_OP_ENTITY_ID, key)
    for ((name, value) in props) {
      val entryLenPos = delta.beginSubmessage(TAG_OP_ENTITY_PROPERTIES)
      delta.writeStringField(TAG_MAP_KEY, name)
      encodeLiteralField(delta, value)
      delta.endSubmessage(entryLenPos)
    }
    delta.write(entityTypeFieldBytes, 0, entityTypeFieldBytes.size)
    delta.endSubmessage(opLenPos)
    lastStats.entitiesWritten++
    if (recordStats) {
      val propKeys = props.keys
      val cached = cachedPropKeys
      val keySet =
        if (cached != null && cached == propKeys) {
          cached
        } else {
          propKeys.toSet().also { cachedPropKeys = it }
        }
      lastStats.writtenProperties[key] = keySet
    }
  }

  private fun writeSetOp(
    delta: ProtoBuf,
    prev: List<String>,
    next: List<String>,
    removed: List<String>,
    recordStats: Boolean,
  ) {
    if (prev == next) return
    val (kind, keys) =
      when {
        // Pure tail append: every previous key is still first, in order.
        prev.isNotEmpty() &&
          removed.isEmpty() &&
          next.size > prev.size &&
          next.subList(0, prev.size) == prev -> SetChange.ADD to next.subList(prev.size, next.size)
        // Pure removal: the survivors keep their order and nothing was inserted.
        removed.isNotEmpty() &&
          prev.size - removed.size == next.size &&
          removed.size <= next.size &&
          isOrderedSubsequence(prev, next) -> SetChange.REMOVE to removed
        else -> SetChange.REPLACE to next
      }
    val opLenPos = delta.beginSubmessage(TAG_DELTA_OPERATIONS)
    val opType =
      when (kind) {
        SetChange.ADD -> PATCH_OP_ADD
        SetChange.REMOVE -> PATCH_OP_REMOVE
        else -> PATCH_OP_REPLACE
      }
    delta.writeVarintField(TAG_OP_FIELD, opType.toLong())
    delta.write(setIdFieldBytes, 0, setIdFieldBytes.size)
    for (i in 0 until keys.size) {
      val key = keys[i]
      delta.writePrefixedStringField(TAG_OP_ENTITY_IDS, entityPrefixBytes, key)
      if (recordStats) {
        lastStats.setKeys.add("$entityType:$key")
      }
    }
    delta.endSubmessage(opLenPos)
    lastStats.setChange = kind
  }

  private fun isOrderedSubsequence(prev: List<String>, next: List<String>): Boolean {
    var j = 0
    for (key in prev) {
      if (j < next.size && next[j] == key) j++
    }
    return j == next.size
  }

  private fun encodeLiteralField(out: ProtoBuf, value: Any) {
    when (value) {
      is String -> {
        val valLenPos = out.beginSubmessage(TAG_MAP_VALUE)
        out.writeStringField(TAG_LITERAL_STRING, value)
        out.endSubmessage(valLenPos)
      }
      is Boolean -> out.writeMapBoolValue(value)
      is Number -> out.writeMapDoubleValue(java.lang.Double.doubleToRawLongBits(value.toDouble()))
      else ->
        throw IllegalArgumentException(
          "Unsupported entity property value ${value.javaClass.name}; use String, Boolean or Number"
        )
    }
  }

  private class ProtoBuf(initialCapacity: Int) {
    var buf = ByteArray(initialCapacity)
    var len = 0

    fun reset() {
      len = 0
    }

    fun ensureCapacity(minCapacity: Int) {
      if (minCapacity <= buf.size) return
      var cap = buf.size
      while (cap < minCapacity) cap = cap shl 1
      buf = buf.copyOf(cap)
    }

    fun write(b: Int) {
      ensureCapacity(len + 1)
      buf[len++] = b.toByte()
    }

    fun write(src: ByteArray, offset: Int, count: Int) {
      if (count <= 0) return
      ensureCapacity(len + count)
      System.arraycopy(src, offset, buf, len, count)
      len += count
    }

    /**
     * Writes [tagByte] and reserves 1 byte for the submessage payload length (covering the common
     * `< 128` byte case with zero copies). Call [endSubmessage] with the returned position.
     */
    fun beginSubmessage(tagByte: Int): Int {
      ensureCapacity(len + 2)
      buf[len++] = tagByte.toByte()
      val lenPos = len
      len++
      return lenPos
    }

    /**
     * Completes a submessage started by [beginSubmessage]. If the payload reached 128+ bytes,
     * shifts the payload in place by 1–4 bytes to fit the multi-byte varint length.
     */
    fun endSubmessage(lenPos: Int) {
      val payloadLen = len - (lenPos + 1)
      if (payloadLen < 0x80) {
        buf[lenPos] = payloadLen.toByte()
      } else {
        patchMultiByteLen(lenPos, payloadLen)
      }
    }

    private fun patchMultiByteLen(lenPos: Int, payloadLen: Int) {
      val varintBytes =
        when {
          payloadLen < (1 shl 14) -> 2
          payloadLen < (1 shl 21) -> 3
          payloadLen < (1 shl 28) -> 4
          else -> 5
        }
      val extra = varintBytes - 1
      ensureCapacity(len + extra)
      System.arraycopy(buf, lenPos + 1, buf, lenPos + varintBytes, payloadLen)
      len += extra
      var x = payloadLen
      var p = lenPos
      while (x and 0x7F.inv() != 0) {
        buf[p++] = ((x and 0x7F) or 0x80).toByte()
        x = x ushr 7
      }
      buf[p] = x.toByte()
    }

    fun writeVarintField(tagByte: Int, v: Long) {
      ensureCapacity(len + 11)
      val b = buf
      var p = len
      b[p++] = tagByte.toByte()
      var x = v
      while (x and 0x7FL.inv() != 0L) {
        b[p++] = ((x and 0x7F) or 0x80).toByte()
        x = x ushr 7
      }
      b[p++] = x.toByte()
      len = p
    }

    fun writeStringField(tagByte: Int, s: String) {
      val lenPos = beginSubmessage(tagByte)
      writeUtf8(s)
      endSubmessage(lenPos)
    }

    fun writePrefixedStringField(tagByte: Int, prefix: ByteArray, s: String) {
      val lenPos = beginSubmessage(tagByte)
      write(prefix, 0, prefix.size)
      writeUtf8(s)
      endSubmessage(lenPos)
    }

    fun writeMapDoubleValue(bits: Long) {
      ensureCapacity(len + 11)
      val b = buf
      var p = len
      b[p++] = TAG_MAP_VALUE.toByte()
      b[p++] = 9
      b[p++] = TAG_LITERAL_DOUBLE.toByte()
      b[p++] = (bits and 0xFF).toByte()
      b[p++] = ((bits ushr 8) and 0xFF).toByte()
      b[p++] = ((bits ushr 16) and 0xFF).toByte()
      b[p++] = ((bits ushr 24) and 0xFF).toByte()
      b[p++] = ((bits ushr 32) and 0xFF).toByte()
      b[p++] = ((bits ushr 40) and 0xFF).toByte()
      b[p++] = ((bits ushr 48) and 0xFF).toByte()
      b[p++] = ((bits ushr 56) and 0xFF).toByte()
      len = p
    }

    fun writeMapBoolValue(v: Boolean) {
      ensureCapacity(len + 4)
      val b = buf
      var p = len
      b[p++] = TAG_MAP_VALUE.toByte()
      b[p++] = 2
      b[p++] = TAG_LITERAL_BOOL.toByte()
      b[p++] = if (v) 1 else 0
      len = p
    }

    fun writeUtf8(s: String) {
      val n = s.length
      if (n == 0) return
      ensureCapacity(len + n * 4)
      var i = 0
      var p = len
      val b = buf
      while (i < n) {
        val c = s[i].code
        if (c < 0x80) {
          b[p++] = c.toByte()
          i++
        } else if (c < 0x800) {
          b[p++] = (0xC0 or (c ushr 6)).toByte()
          b[p++] = (0x80 or (c and 0x3F)).toByte()
          i++
        } else if (c in 0xD800..0xDBFF && i + 1 < n && s[i + 1].code in 0xDC00..0xDFFF) {
          val cp = 0x10000 + (((c - 0xD800) shl 10) or (s[i + 1].code - 0xDC00))
          b[p++] = (0xF0 or (cp ushr 18)).toByte()
          b[p++] = (0x80 or ((cp ushr 12) and 0x3F)).toByte()
          b[p++] = (0x80 or ((cp ushr 6) and 0x3F)).toByte()
          b[p++] = (0x80 or (cp and 0x3F)).toByte()
          i += 2
        } else {
          b[p++] = (0xE0 or (c ushr 12)).toByte()
          b[p++] = (0x80 or ((c ushr 6) and 0x3F)).toByte()
          b[p++] = (0x80 or (c and 0x3F)).toByte()
          i++
        }
      }
      len = p
    }

    fun toByteArray(): ByteArray = buf.copyOf(len)
  }

  private companion object {
    // StateDelta
    const val DELTA_OPERATIONS = 3
    // StatePatchOperation
    const val OP_FIELD = 1
    const val OP_ENTITY_ID = 8
    const val OP_SET_ID = 9
    const val OP_ENTITY_PROPERTIES = 11
    const val OP_ENTITY_IDS = 12
    const val OP_ENTITY_TYPE = 16
    // map<string, LiteralValue> entry
    const val MAP_KEY = 1
    const val MAP_VALUE = 2
    // LiteralValue
    const val LITERAL_STRING = 1
    const val LITERAL_DOUBLE = 2
    const val LITERAL_BOOL = 3
    // PatchOpType
    const val PATCH_OP_REPLACE = 0
    const val PATCH_OP_ADD = 1
    const val PATCH_OP_REMOVE = 2

    const val WIRE_VARINT = 0
    const val WIRE_FIXED64 = 1
    const val WIRE_LEN = 2

    // Precomputed single-byte wire tags ((field shl 3) or wireType)
    const val TAG_DELTA_OPERATIONS = (DELTA_OPERATIONS shl 3) or WIRE_LEN
    const val TAG_OP_FIELD = (OP_FIELD shl 3) or WIRE_VARINT
    const val TAG_OP_ENTITY_ID = (OP_ENTITY_ID shl 3) or WIRE_LEN
    const val TAG_OP_ENTITY_PROPERTIES = (OP_ENTITY_PROPERTIES shl 3) or WIRE_LEN
    const val TAG_OP_ENTITY_IDS = (OP_ENTITY_IDS shl 3) or WIRE_LEN
    const val TAG_MAP_KEY = (MAP_KEY shl 3) or WIRE_LEN
    const val TAG_MAP_VALUE = (MAP_VALUE shl 3) or WIRE_LEN
    const val TAG_LITERAL_STRING = (LITERAL_STRING shl 3) or WIRE_LEN
    const val TAG_LITERAL_DOUBLE = (LITERAL_DOUBLE shl 3) or WIRE_FIXED64
    const val TAG_LITERAL_BOOL = (LITERAL_BOOL shl 3) or WIRE_VARINT

    fun encodeLenFieldBytes(field: Int, payload: ByteArray): ByteArray {
      val out = ProtoBuf(payload.size + 8)
      writeVarint(out, ((field shl 3) or WIRE_LEN).toLong())
      writeVarint(out, payload.size.toLong())
      out.write(payload, 0, payload.size)
      return out.toByteArray()
    }

    fun writeVarint(out: ProtoBuf, v: Long) {
      var x = v
      while (x and 0x7FL.inv() != 0L) {
        out.write(((x and 0x7F) or 0x80).toInt())
        x = x ushr 7
      }
      out.write(x.toInt())
    }
  }
}
