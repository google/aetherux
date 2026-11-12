/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.render

import java.io.ByteArrayOutputStream

/**
 * The payload of the event that fired an action: `$event` in the action's expressions
 * (STATE_SEMANTICS.md §10). Captured when the gesture happens and bound only while that action's
 * commands are evaluated; it never enters state.
 *
 * The engine sees it as the local `$event`: [withEvent] appends a serialized `LiteralStruct
 * {"$event": {...}}` to the action's `row_scope` bytes, and protobuf merges the two maps. Values
 * are strings, numbers (doubles) or booleans.
 */
class InteractionEvent(val fields: Map<String, Any>) {

  /** The serialized `LiteralStruct` of [fields] (what a host function receives as its event). */
  fun encodeFields(): ByteArray {
    val out = ByteArrayOutputStream()
    for ((name, value) in fields) {
      writeMapEntry(out, name, encodeValue(value) ?: continue)
    }
    return out.toByteArray()
  }

  /** The serialized `LiteralStruct {"$event": <fields>}` merged into a row scope. */
  fun encodeScope(): ByteArray {
    val struct = encodeFields()
    val value = ByteArrayOutputStream()
    writeTag(value, LITERAL_STRUCT_VALUE, WIRE_LEN)
    writeBytes(value, struct)
    val out = ByteArrayOutputStream()
    writeMapEntry(out, EVENT_LOCAL, value.toByteArray())
    return out.toByteArray()
  }

  override fun toString(): String = "InteractionEvent($fields)"

  companion object {
    /** The local the engine binds the payload to. */
    const val EVENT_LOCAL = "\$event"

    /** An event from `name to value` pairs; null values are dropped. */
    fun of(vararg pairs: Pair<String, Any?>): InteractionEvent {
      val map = LinkedHashMap<String, Any>(pairs.size)
      for ((k, v) in pairs) {
        if (v != null) map[k] = v
      }
      return InteractionEvent(map)
    }

    /**
     * The `$event` fields struct inside a merged scope (the last `$event` entry wins, as protobuf
     * map merging does), or null when the scope carries none.
     */
    fun extractFields(scope: ByteArray): ByteArray? {
      var found: ByteArray? = null
      forEachField(scope) { field, wire, payload ->
        if (field == 1 && wire == WIRE_LEN && payload != null) {
          var key: String? = null
          var value: ByteArray? = null
          forEachField(payload) { f, w, p ->
            if (w == WIRE_LEN && p != null) {
              if (f == 1) key = String(p, Charsets.UTF_8) else if (f == 2) value = p
            }
          }
          if (key == EVENT_LOCAL && value != null) {
            forEachField(value!!) { f, w, p ->
              if (f == LITERAL_STRUCT_VALUE && w == WIRE_LEN && p != null) found = p
            }
          }
        }
      }
      return found
    }

    // LiteralValue field numbers (layout.proto).
    private const val LITERAL_STRING = 1
    private const val LITERAL_DOUBLE = 2
    private const val LITERAL_BOOL = 3
    private const val LITERAL_LIST_VALUE = 5
    private const val LITERAL_STRUCT_VALUE = 6
    private const val WIRE_VARINT = 0
    private const val WIRE_FIXED64 = 1
    private const val WIRE_LEN = 2
    private const val WIRE_FIXED32 = 5

    private fun encodeValue(value: Any): ByteArray? {
      val out = ByteArrayOutputStream()
      when (value) {
        is String -> {
          writeTag(out, LITERAL_STRING, WIRE_LEN)
          writeBytes(out, value.toByteArray(Charsets.UTF_8))
        }
        is Boolean -> {
          writeTag(out, LITERAL_BOOL, WIRE_VARINT)
          writeVarint(out, if (value) 1L else 0L)
        }
        is Number -> {
          writeTag(out, LITERAL_DOUBLE, WIRE_FIXED64)
          val bits = java.lang.Double.doubleToRawLongBits(value.toDouble())
          for (i in 0 until 8) out.write(((bits ushr (8 * i)) and 0xFF).toInt())
        }
        is Map<*, *> -> {
          val nested = ByteArrayOutputStream()
          for ((k, v) in value) {
            val keyStr = k as? String ?: continue
            val encoded = v?.let { encodeValue(it) } ?: continue
            writeMapEntry(nested, keyStr, encoded)
          }
          writeTag(out, LITERAL_STRUCT_VALUE, WIRE_LEN)
          writeBytes(out, nested.toByteArray())
        }
        is List<*> -> {
          val nested = ByteArrayOutputStream()
          for (item in value) {
            val encoded = item?.let { encodeValue(it) } ?: continue
            writeTag(nested, 1, WIRE_LEN)
            writeBytes(nested, encoded)
          }
          writeTag(out, LITERAL_LIST_VALUE, WIRE_LEN)
          writeBytes(out, nested.toByteArray())
        }
        else -> return null
      }
      return out.toByteArray()
    }

    private fun writeMapEntry(out: ByteArrayOutputStream, key: String, value: ByteArray) {
      val entry = ByteArrayOutputStream()
      writeTag(entry, 1, WIRE_LEN)
      writeBytes(entry, key.toByteArray(Charsets.UTF_8))
      writeTag(entry, 2, WIRE_LEN)
      writeBytes(entry, value)
      writeTag(out, 1, WIRE_LEN)
      writeBytes(out, entry.toByteArray())
    }

    private fun writeTag(out: ByteArrayOutputStream, field: Int, wire: Int) =
      writeVarint(out, ((field shl 3) or wire).toLong())

    private fun writeBytes(out: ByteArrayOutputStream, bytes: ByteArray) {
      writeVarint(out, bytes.size.toLong())
      out.write(bytes)
    }

    private fun writeVarint(out: ByteArrayOutputStream, v: Long) {
      var x = v
      while (x and 0x7FL.inv() != 0L) {
        out.write(((x and 0x7F) or 0x80).toInt())
        x = x ushr 7
      }
      out.write(x.toInt())
    }

    /** Calls [visit] for each top-level field; `payload` is set for length-delimited ones. */
    private inline fun forEachField(
      bytes: ByteArray,
      visit: (field: Int, wire: Int, payload: ByteArray?) -> Unit,
    ) {
      var i = 0
      while (i < bytes.size) {
        var tag = 0L
        var shift = 0
        while (i < bytes.size) {
          val b = bytes[i++].toInt() and 0xFF
          tag = tag or ((b and 0x7F).toLong() shl shift)
          shift += 7
          if (b and 0x80 == 0) break
        }
        val field = (tag ushr 3).toInt()
        when ((tag and 7).toInt()) {
          WIRE_VARINT -> {
            while (i < bytes.size && bytes[i++].toInt() and 0x80 != 0) {}
            visit(field, WIRE_VARINT, null)
          }
          WIRE_FIXED64 -> {
            i += 8
            visit(field, WIRE_FIXED64, null)
          }
          WIRE_FIXED32 -> {
            i += 4
            visit(field, WIRE_FIXED32, null)
          }
          WIRE_LEN -> {
            var len = 0L
            shift = 0
            while (i < bytes.size) {
              val b = bytes[i++].toInt() and 0xFF
              len = len or ((b and 0x7F).toLong() shl shift)
              shift += 7
              if (b and 0x80 == 0) break
            }
            val end = i + len.toInt()
            if (len < 0 || end > bytes.size) return
            visit(field, WIRE_LEN, bytes.copyOfRange(i, end))
            i = end
          }
          else -> return
        }
      }
    }
  }
}

/** This scope with [event] bound as `$event`; unchanged when [event] is null. */
fun ClientRowScope.withEvent(event: InteractionEvent?): ClientRowScope =
  if (event == null) this else ClientRowScope(bytes + event.encodeScope())
