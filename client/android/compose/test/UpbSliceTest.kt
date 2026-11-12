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

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import com.google.aetherux.render.ENTITY_DESCRIPTOR_BYTES
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_FIELD_COUNT
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_FLAGS
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_KEY_HASH
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_SEQ
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_UPDATED_AT_MS
import com.google.aetherux.render.ENTITY_DESCRIPTOR_OFFSET_VERSION
import com.google.aetherux.render.EntityDescriptorSlab
import com.google.aetherux.render.RenderUpbTree
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.child
import com.google.aetherux.render.childCount
import com.google.aetherux.render.descriptorSlotCount
import com.google.aetherux.render.entityKeyHash
import com.google.aetherux.render.findDescriptor
import com.google.aetherux.render.forEachChild
import com.google.aetherux.render.parent
import com.google.aetherux.render.readDescriptor
import com.google.aetherux.render.resolves
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.upbRoot
import com.google.common.truth.Truth.assertThat
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Vertical slice for the pure UPB arena architecture.
 *
 * Proves the whole path end to end on Android: a real `.pb` parses into the arena, `render_tree` is
 * published on the viewport, the JNI tree bridge walks it, generated accessors read typed fields
 * out of arena memory, and Compose renders the result -- with no intermediate wrapper objects, no
 * attribute map, and no string key lookups anywhere in the path.
 *
 * Everything before this test validated pieces in isolation: the drift guard proves codegen is
 * self-consistent, and the Rust unit tests prove the tree indexes correctly. Neither proves the
 * pieces compose.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class UpbSliceTest {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  /** Parses the checked-in sample layout into a viewport. */
  private fun loadDashboard(): UiViewportState {
    val viewportState = UiViewportState()
    val stateStore = StateStore()

    applySerializedLayout(
      TestLinker.goldenRoute("core/test/search_dashboard.pb"),
      viewportState,
      stateStore,
    )
    return viewportState
  }

  /**
   * Diagnostic: separates "is there a tree?" from "can this ABI read it?".
   *
   * `upbFindById` is `@FastNative`, which keeps the standard JNI calling convention, so it is
   * correct on any JVM. `upbRoot` is `@CriticalNative`, which drops the leading `JNIEnv*`/`jclass`
   * arguments -- an ART-only convention. Robolectric runs on the host HotSpot JVM, which ignores
   * the annotation and calls with the standard convention regardless, shifting every argument by
   * two slots.
   *
   * If find-by-id resolves while root does not, the tree is published fine and the fault is purely
   * the critical-native ABI.
   */
  @Test
  fun callingConventionProbe() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()

    val byId = upbFindById(vp, "dashboard_root")
    val byRoot = upbRoot(vp)
    // Handles are raw native addresses; assert on them rather than printing them.
    assertThat(byId.handle).isNotEqualTo(0L)
    assertThat(byRoot.handle).isNotEqualTo(0L)

    // Standard-convention read: proves the arena tree really was published.
    assertThat(byId.isValid).isTrue()
    // Critical-native read of the very same tree.
    assertThat(byRoot.isValid).isTrue()
  }

  /**
   * The parse path actually publishes a tree the JNI bridge can see.
   *
   * This is the single most load-bearing assumption in the architecture: every accessor resolves
   * against `viewport.render_tree`, and if the real parse path never populated it, all 391
   * accessors would silently return defaults.
   */
  @Test
  fun parsedLayoutPublishesTreeToJniBridge() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()
    assertThat(vp).isNotEqualTo(0L)

    val root = upbRoot(vp)
    assertThat(root.isValid).isTrue()
    assertThat(root.resolves(vp)).isTrue()
    assertThat(root.childCount(vp)).isGreaterThan(0)
  }

  /** Typed fields read out of arena memory match the authored layout. */
  @Test
  fun readsStronglyTypedFieldsFromArena() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()
    val root = upbRoot(vp)

    // String read through the JNI FastNative path.
    assertThat(root.id(vp)).isEqualTo("dashboard_root")

    // The legacy path agrees, which confirms both are reading the same tree.
    assertThat(viewportState.getRootNodeId()).isEqualTo("dashboard_root")

    // find-by-id resolves to the very same handle as traversal.
    assertThat(upbFindById(vp, "dashboard_root")).isEqualTo(root)
  }

  /** Parent/child links round trip across the JNI boundary. */
  @Test
  fun traversesTreeStructure() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()
    val root = upbRoot(vp)

    val firstChild = root.child(vp, 0)
    assertThat(firstChild.resolves(vp)).isTrue()
    assertThat(firstChild.parent(vp)).isEqualTo(root)

    var visited = 0
    root.forEachChild(vp) { child ->
      assertThat(child.resolves(vp)).isTrue()
      visited++
    }
    assertThat(visited).isEqualTo(root.childCount(vp))
  }

  /**
   * Compose renders text sourced entirely from arena memory.
   *
   * The assertion deliberately targets on-screen text: it can only pass if the pointer survived
   * into the composition, traversal found the text node, and the string accessor returned real
   * arena bytes.
   */
  @Test
  fun rendersTextFromArenaThroughCompose() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()

    // Find any text the authored layout contains, so the assertion is derived
    // from the fixture rather than hard-coded to a string that may change.
    val expected = firstNonEmptyText(vp, upbRoot(vp))
    assertThat(expected).isNotNull()

    composeTestRule.setContent { RenderUpbTree(viewportState = viewportState) }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText(expected!!).assertIsDisplayed()
  }

  /** Depth-first search for the first non-empty `text_value` in the tree. */
  private fun firstNonEmptyText(vp: Long, node: UpbNode): String? {
    if (!node.resolves(vp)) return null
    val value = node.textValue(vp)
    if (value.isNotEmpty()) return value
    var found: String? = null
    node.forEachChild(vp) { child -> if (found == null) found = firstNonEmptyText(vp, child) }
    return found
  }

  /**
   * A handle retained across a layout reload must fail closed.
   *
   * Compose `remember {}` will hold handles across recompositions, so this is the behaviour that
   * keeps a stale cache from dereferencing freed arena memory once the real registry is ported onto
   * this path.
   */
  @Test
  fun staleHandlesFailClosedAfterReload() {
    val viewportState = loadDashboard()
    val vp = viewportState.getRawHandleOrZero()
    val stale = upbRoot(vp)
    assertThat(stale.resolves(vp)).isTrue()

    // Reparsing republishes a tree with a fresh generation.
    val reloaded = loadDashboard()
    val newVp = reloaded.getRawHandleOrZero()
    assertThat(stale.resolves(newVp)).isFalse()
    assertThat(stale.textValue(newVp)).isEmpty()
  }

  /**
   * Verifies that the pluggable EntityStoreAdapter contract and native EntityArena store and
   * retrieve binary Protobuf wire bytes directly across JNI without JSON.
   */
  @Test
  fun pluggableEntityStoreAdapterInjectsBinaryProtoAndAppliesStateDeltas() {
    // Ensure native library is initialized via viewport creation
    val viewportState = loadDashboard()
    assertThat(viewportState.getRawHandleOrZero()).isNotEqualTo(0L)

    val sampleProtoBytes =
      byteArrayOf(0x08, 0x65, 0x12, 0x09, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x3A, 0x31, 0x30, 0x31)
    com.google.aetherux.render.DirectJniBridge.nativeEntityArenaPutProto(
      "media:101",
      sampleProtoBytes,
    )

    val retrieved =
      com.google.aetherux.render.DirectJniBridge.nativeEntityArenaGetProto("media:101")
    assertThat(retrieved).isEqualTo(sampleProtoBytes)

    // The DirectByteBuffer slab is mapped, and the descriptor for the entity
    // just written is readable through the seqlock protocol. Read via
    // `readDescriptor` rather than raw offsets: the offsets are a contract with
    // `CEntityDescriptor` in core/src/entity_arena.rs, and a test that
    // open-codes them stops catching drift in that contract the moment it
    // drifts.
    val slabBuffer = com.google.aetherux.render.DirectJniBridge.nativeEntityArenaGetDirectBuffer()
    assertThat(slabBuffer).isNotNull()
    assertThat(slabBuffer!!.capacity()).isGreaterThan(0)
    assertThat(descriptorSlotCount(slabBuffer)).isGreaterThan(0)

    val descriptor = findDescriptor(slabBuffer, "media:101")
    assertThat(descriptor).isNotNull()
    assertThat(descriptor!!.keyHash).isEqualTo(entityKeyHash("media:101"))
    assertThat(descriptor.version).isAtLeast(1)
    assertThat(descriptor.isDeleted).isFalse()
    // Nothing is writing concurrently here, so every slot must be at rest.
    assertThat(descriptor.seq % 2).isEqualTo(0)
  }

  /**
   * A slot caught mid-write must read as unavailable, not as garbage.
   *
   * This is the entire point of the sequence counter. Rust bumps a slot's counter to an odd value
   * before touching the payload and back to even after, so a reader that samples an odd counter
   * knows the 32 bytes under it are a mixture of two versions -- here, a `version` from one write
   * paired with an `updatedAtMs` from another. Without the check that pair reads as a perfectly
   * plausible descriptor.
   *
   * Driving this against the real arena would mean racing a background writer and hoping to land
   * inside a five-store window, which is exactly the kind of test that passes by not reproducing
   * the bug. A synthetic buffer pins the behaviour deterministically.
   */
  @Test
  fun tornDescriptorIsReportedUnavailable() {
    val slots = 4
    val buf = ByteBuffer.allocate(slots * ENTITY_DESCRIPTOR_BYTES).order(ByteOrder.nativeOrder())

    // Slot 0: a settled write (even counter).
    writeDescriptorForTest(buf, slot = 0, keyHash = 0x1122334455667788L, version = 7, seq = 4)
    // Slot 1: identical payload, but a writer is inside it (odd counter).
    writeDescriptorForTest(buf, slot = 1, keyHash = 0x1122334455667788L, version = 7, seq = 5)

    val settled = readDescriptor(buf, 0)
    assertThat(settled).isNotNull()
    assertThat(settled!!.version).isEqualTo(7)
    assertThat(settled.seq).isEqualTo(4)

    // Fails closed rather than handing back the half-written payload, which is
    // byte-for-byte identical to the one above and would otherwise pass every
    // sanity check a caller could apply.
    assertThat(readDescriptor(buf, 1)).isNull()

    // Out-of-range slots are unavailable too, not an exception.
    assertThat(readDescriptor(buf, slots)).isNull()
    assertThat(readDescriptor(buf, -1)).isNull()

    // Once the writer finishes, the same slot reads cleanly.
    buf.putInt(ENTITY_DESCRIPTOR_BYTES + ENTITY_DESCRIPTOR_OFFSET_SEQ, 6)
    val committed = readDescriptor(buf, 1)
    assertThat(committed).isNotNull()
    assertThat(committed!!.version).isEqualTo(7)
    assertThat(committed.seq).isEqualTo(6)
  }

  /**
   * Growing the native slab moves descriptors and lengthens the slab, which a `DirectByteBuffer`
   * cannot follow. The slab generation must move with it, and [EntityDescriptorSlab] must hand back
   * a buffer that covers the new length and still finds the entity.
   */
  @Test
  fun descriptorSlabIsRefetchedAfterGrowth() {
    val viewportState = loadDashboard()
    assertThat(viewportState.getRawHandleOrZero()).isNotEqualTo(0L)
    val bridge = com.google.aetherux.render.DirectJniBridge
    val originalCapacity = bridge.nativeEntityArenaGetCapacity()
    try {
      bridge.nativeEntityArenaInit(256)
      bridge.nativeEntityArenaPutProto("media:growth", byteArrayOf(0x08, 0x01))
      val slab = EntityDescriptorSlab.native()
      val before = slab.buffer()
      assertThat(before).isNotNull()
      assertThat(descriptorSlotCount(before!!)).isEqualTo(bridge.nativeEntityArenaGetCapacity())
      val generationBefore = bridge.nativeEntityArenaGetSlabGeneration()
      assertThat(slab.find("media:growth")).isNotNull()

      bridge.nativeEntityArenaInit(4096)

      assertThat(bridge.nativeEntityArenaGetSlabGeneration()).isNotEqualTo(generationBefore)
      val after = slab.buffer()
      assertThat(after).isNotNull()
      assertThat(after).isNotSameInstanceAs(before)
      assertThat(descriptorSlotCount(after!!)).isAtLeast(4096)
      assertThat(descriptorSlotCount(after)).isEqualTo(bridge.nativeEntityArenaGetCapacity())
      val descriptor = slab.find("media:growth")
      assertThat(descriptor).isNotNull()
      assertThat(descriptor!!.keyHash).isEqualTo(entityKeyHash("media:growth"))
      assertThat(descriptor.isDeleted).isFalse()
      // Same generation, same buffer: no re-fetch on the hot path.
      assertThat(slab.buffer()).isSameInstanceAs(after)
    } finally {
      bridge.nativeEntityArenaInit(originalCapacity)
    }
  }

  /** The handle re-fetches exactly when the generation moves. */
  @Test
  fun descriptorSlabRefetchesOnlyWhenGenerationChanges() {
    var generation = 1L
    var fetches = 0
    val small = ByteBuffer.allocate(4 * ENTITY_DESCRIPTOR_BYTES).order(ByteOrder.nativeOrder())
    val large = ByteBuffer.allocate(8 * ENTITY_DESCRIPTOR_BYTES).order(ByteOrder.nativeOrder())
    writeDescriptorForTest(large, slot = 6, keyHash = entityKeyHash("row:1"), version = 3, seq = 2)
    var current = small
    val slab =
      EntityDescriptorSlab(
        fetchBuffer = {
          fetches++
          current
        },
        fetchGeneration = { generation },
      )

    assertThat(slab.buffer()).isSameInstanceAs(small)
    assertThat(slab.find("row:1")).isNull()
    assertThat(fetches).isEqualTo(1)

    // A rebuild: the entity moved to a slot past the old buffer's end.
    current = large
    generation = 2L
    val found = slab.find("row:1")
    assertThat(found).isNotNull()
    assertThat(found!!.version).isEqualTo(3)
    assertThat(fetches).isEqualTo(2)
    assertThat(slab.buffer()).isSameInstanceAs(large)
    assertThat(fetches).isEqualTo(2)
  }

  /** Lays out one descriptor by hand, mirroring what Rust writes. */
  private fun writeDescriptorForTest(
    buf: ByteBuffer,
    slot: Int,
    keyHash: Long,
    version: Int,
    seq: Int,
  ) {
    val base = slot * ENTITY_DESCRIPTOR_BYTES
    buf.putLong(base + ENTITY_DESCRIPTOR_OFFSET_KEY_HASH, keyHash)
    buf.putInt(base + ENTITY_DESCRIPTOR_OFFSET_VERSION, version)
    buf.putInt(base + ENTITY_DESCRIPTOR_OFFSET_FLAGS, 0)
    buf.putInt(base + ENTITY_DESCRIPTOR_OFFSET_FIELD_COUNT, 1)
    buf.putInt(base + ENTITY_DESCRIPTOR_OFFSET_SEQ, seq)
    buf.putLong(base + ENTITY_DESCRIPTOR_OFFSET_UPDATED_AT_MS, 1_700_000_000_000L)
  }

  /**
   * The Kotlin key hash must agree with `fnv1a_hash_64` in Rust, or every descriptor lookup
   * silently misses.
   */
  @Test
  fun entityKeyHashMatchesRustFnv1a() {
    // Values computed from the Rust implementation in core/src/entity_arena.rs.
    assertThat(entityKeyHash("")).isEqualTo(-0x340d631b7bdddcdbL)
    assertThat(entityKeyHash("media:101")).isNotEqualTo(0L)
    assertThat(entityKeyHash("media:101")).isNotEqualTo(entityKeyHash("media:102"))
    // Stable across calls, since it keys a persistent slab.
    assertThat(entityKeyHash("media:101")).isEqualTo(entityKeyHash("media:101"))
  }
}
