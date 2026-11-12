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

package com.google.aetherux

import com.google.aetherux.render.KeyedEntityListSync
import com.google.aetherux.render.KeyedEntityListSync.SetChange
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class KeyedEntityListSyncTest {
  private data class Row(val id: Int, val label: String)

  private fun sync() =
    KeyedEntityListSync<Row>(
      setId = "set:rows",
      entityType = "row",
      keyOf = { it.id.toString() },
      propertiesOf = { mapOf("id" to it.id, "label" to it.label) },
    )

  private fun rows(vararg ids: Int) = ids.map { Row(it, "r$it") }

  @Test
  fun initialDiffFromEmptyEmitsReplaceAndWritesEveryEntity() {
    val s = sync()
    assertThat(s.diff(rows(1, 2))).isNotNull()
    val st = s.lastStats
    assertThat(st.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(st.setKeys).containsExactly("row:1", "row:2").inOrder()
    assertThat(st.writtenProperties.keys).containsExactly("1", "2")
    assertThat(st.entitiesDeleted).isEqualTo(0)
    assertThat(s.diff(rows(1, 2))).isNull()
  }

  @Test
  fun unchangedListProducesNoDelta() {
    val s = sync()
    s.reset(rows(1, 2, 3))
    assertThat(s.diff(rows(1, 2, 3))).isNull()
  }

  @Test
  fun changedPropertyWritesOnlyThatProperty() {
    val s = sync()
    s.reset(rows(1, 2, 3))
    assertThat(s.diff(listOf(Row(1, "r1"), Row(2, "r2 !!!"), Row(3, "r3")))).isNotNull()
    val st = s.lastStats
    assertThat(st.setChange).isEqualTo(SetChange.NONE)
    assertThat(st.writtenProperties).containsExactly("2", setOf("label"))
    assertThat(st.entitiesDeleted).isEqualTo(0)
  }

  @Test
  fun tailAppendIsAnAddOfOnlyTheNewKeys() {
    val s = sync()
    s.reset(rows(1, 2))
    s.diff(rows(1, 2, 3, 4))
    val st = s.lastStats
    assertThat(st.setChange).isEqualTo(SetChange.ADD)
    assertThat(st.setKeys).containsExactly("row:3", "row:4").inOrder()
    assertThat(st.writtenProperties.keys).containsExactly("3", "4")
  }

  @Test
  fun removalIsARemoveAndDeletesTheEntities() {
    val s = sync()
    s.reset(rows(1, 2, 3, 4))
    s.diff(rows(1, 3, 4))
    val st = s.lastStats
    assertThat(st.setChange).isEqualTo(SetChange.REMOVE)
    assertThat(st.setKeys).containsExactly("row:2")
    assertThat(st.entitiesDeleted).isEqualTo(1)
    assertThat(st.entitiesWritten).isEqualTo(0)
  }

  @Test
  fun largeRemovalFallsBackToReplaceWhenThatIsSmaller() {
    val s = sync()
    s.reset(rows(1, 2, 3, 4, 5))
    s.diff(rows(5))
    assertThat(s.lastStats.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(s.lastStats.setKeys).containsExactly("row:5")
    assertThat(s.lastStats.entitiesDeleted).isEqualTo(4)
  }

  @Test
  fun reorderIsOneReplaceWithNoEntityWrites() {
    val s = sync()
    s.reset(rows(1, 2, 3))
    s.diff(rows(1, 3, 2))
    val st = s.lastStats
    assertThat(st.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(st.setKeys).containsExactly("row:1", "row:3", "row:2").inOrder()
    assertThat(st.entitiesWritten).isEqualTo(0)
  }

  @Test
  fun evictedKeysAreWrittenInFullWhenTheyReturn() {
    val s = sync()
    s.reset(rows(1, 2))
    s.diff(rows(10, 20))
    assertThat(s.lastStats.entitiesDeleted).isEqualTo(2)
    s.diff(rows(1, 2))
    assertThat(s.lastStats.writtenProperties)
      .containsExactly("1", setOf("id", "label"), "2", setOf("id", "label"))
  }

  @Test
  fun clearingRemovesEveryEntity() {
    val s = sync()
    s.reset(rows(1, 2, 3))
    assertThat(s.diff(emptyList())).isNotNull()
    assertThat(s.lastStats.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(s.lastStats.entitiesDeleted).isEqualTo(3)
    assertThat(s.size).isEqualTo(0)
  }

  @Test
  fun encodesAStateDeltaWithOneOperationPerChange() {
    val s = sync()
    s.reset(rows(1, 2))
    val bytes = s.diff(rows(2, 3))!!
    // StateDelta.operations is field 3, length-delimited: every top-level tag is 0x1A.
    var i = 0
    var ops = 0
    while (i < bytes.size) {
      assertThat(bytes[i].toInt()).isEqualTo(0x1A)
      i++
      var len = 0
      var shift = 0
      while (true) {
        val b = bytes[i++].toInt() and 0xFF
        len = len or ((b and 0x7F) shl shift)
        if (b and 0x80 == 0) break
        shift += 7
      }
      i += len
      ops++
    }
    // Write row 3, REPLACE the set (a removal plus an insertion), delete row 1.
    assertThat(ops).isEqualTo(3)
  }

  @Test
  fun encodeDiffPropertyWriterProducesIdenticalWireBytesToMapPath() {
    val mapSync = sync()
    val writerSync =
      KeyedEntityListSync<Row>(
        setId = "set:rows",
        entityType = "row",
        keyOf = { it.id.toString() },
        recordStats = true,
      ) { item, prev ->
        if (prev == null || prev.id != item.id) putInt("id", item.id)
        if (prev == null || prev.label != item.label) putString("label", item.label)
      }

    // 1. Initial mount of 1,000 rows (tests >128B and >4KB submessage length backpatching)
    val initial = (1..1000).map { Row(it, "row_label_$it") }
    val mapMount = mapSync.diff(initial)
    val writerMount = writerSync.diff(initial)
    assertThat(writerMount).isEqualTo(mapMount)
    assertThat(writerSync.lastStats.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(writerSync.lastStats.entitiesWritten).isEqualTo(1000)

    // 2. Partial in-place update (every 10th row, with a >200B string literal)
    val longSuffix = "x".repeat(220)
    val updated = initial.mapIndexed { idx, row ->
      if (idx % 10 == 0) row.copy(label = "${row.label}_$longSuffix") else row
    }
    val mapUpdate = mapSync.diff(updated)
    val writerUpdate = writerSync.diff(updated)
    assertThat(writerUpdate).isEqualTo(mapUpdate)
    assertThat(writerSync.lastStats.setChange).isEqualTo(SetChange.NONE)
    assertThat(writerSync.lastStats.entitiesWritten).isEqualTo(100)

    // 3. Full replacement (1,000 new rows + 1,000 evicted rows)
    val replaced = (1001..2000).map { Row(it, "row_label_$it") }
    val mapReplace = mapSync.diff(replaced)
    val writerReplace = writerSync.diff(replaced)
    assertThat(writerReplace).isEqualTo(mapReplace)
    assertThat(writerSync.lastStats.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(writerSync.lastStats.entitiesWritten).isEqualTo(1000)
    assertThat(writerSync.lastStats.entitiesDeleted).isEqualTo(1000)

    // 4. Same-size list where early items mutated and a middle key diverged (exercises fast-path
    // rollback of delta, stats, and prevByKey before falling back to general path)
    val midDiverged = replaced.mapIndexed { idx, row ->
      when (idx) {
        0 -> row.copy(label = "mutated_before_divergence")
        500 -> Row(9999, "inserted_key")
        else -> row
      }
    }
    val mapDiverged = mapSync.diff(midDiverged)
    val writerDiverged = writerSync.diff(midDiverged)
    assertThat(writerDiverged).isEqualTo(mapDiverged)
    assertThat(writerSync.lastStats.setChange).isEqualTo(SetChange.REPLACE)
    assertThat(writerSync.lastStats.entitiesWritten).isEqualTo(2)
    assertThat(writerSync.lastStats.entitiesDeleted).isEqualTo(1)
    assertThat(writerSync.lastStats.writtenProperties)
      .containsExactly("1001", setOf("label"), "9999", setOf("id", "label"))
  }

  @Test
  fun propertyWriterRewindsOperationWhenNoPropertiesWritten() {
    data class TransientRow(val id: Int, val label: String, val localTag: Int)

    val s =
      KeyedEntityListSync<TransientRow>(
        setId = "set:rows",
        entityType = "row",
        keyOf = { it.id.toString() },
        recordStats = true,
      ) { item, prev ->
        if (prev == null || prev.id != item.id) putInt("id", item.id)
        if (prev == null || prev.label != item.label) putString("label", item.label)
      }
    s.reset(listOf(TransientRow(1, "a", 0), TransientRow(2, "b", 0)))
    // TransientRow(1, "a", 99) != prev, but neither persisted property changed.
    assertThat(s.diff(listOf(TransientRow(1, "a", 99), TransientRow(2, "b", 0)))).isNull()
    assertThat(s.lastStats.entitiesWritten).isEqualTo(0)
    assertThat(s.lastStats.writtenProperties).isEmpty()
  }
}
